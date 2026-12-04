"""Bounded retention of completed, cooperatively managed build jobs on ext4."""
from contextlib import contextmanager
import ctypes
from dataclasses import asdict, dataclass, replace
import errno
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import stat
import subprocess
import time
import uuid

import wiiu_managed_build as managed


NS_PER_HOUR = 3_600_000_000_000
MAX_ENTRIES = 250_000
MAX_DEPTH = 64
ROOT_METADATA = {".managed-root.json", ".root.lock", ".retention-clock.json"}
JOB_ENTRIES = {"started.json", "completed.json", "invocation.json", "service-status", "workspace"}
JOB_FIELDS = ("schema", "kind", "root_id", "job", "directory", "workspace", "unit",
              "artifact_destination", "created_ns", "boot")
RESULT_FIELDS = ("completed_ns", "invocation", "cgroup", "artifact_directory", "sha256")
JOB_ID = re.compile("[0-9a-f]{32}")
SHA256 = re.compile("[0-9a-f]{64}")
BOOT_ID = re.compile("[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}")
RECEIPT = re.compile(r"\.(?:retention-[0-9a-f]{32}\.(?:plan|result)|reclaim-[0-9a-f]{32}\.(?:intent|result))\.json")
ERRORS = (OSError, ValueError, TypeError, KeyError, subprocess.SubprocessError)
LINUX_MACHINE = platform.machine()
SYSCALL = ctypes.CDLL(None, use_errno=True).syscall
SYSCALL.argtypes = (ctypes.c_long,)
SYSCALL.restype = ctypes.c_long
SYS_OPENAT2 = 437
RESOLVE_NO_XDEV = 0x01
RESOLVE_NO_SYMLINKS = 0x04
RESOLVE_BENEATH = 0x08


@dataclass(frozen=True)
class Policy:
    max_age_hours: int
    max_allocated_bytes: int

    def __post_init__(self):
        for value in (self.max_age_hours, self.max_allocated_bytes):
            if type(value) is not int or not 0 <= value <= 2**63 - 1:
                raise ValueError("retention limits must be nonnegative integers up to 2^63 - 1")


class OpenHow(ctypes.Structure):
    _fields_ = [("flags", ctypes.c_uint64), ("mode", ctypes.c_uint64), ("resolve", ctypes.c_uint64)]


class ClockRegression(ValueError):
    pass


@contextmanager
def child(parent, name, *, directory=False, allow_hardlinks=False):
    # Linux assigns this number on both supported WSL host architectures.
    if LINUX_MACHINE not in ("x86_64", "aarch64"):
        raise ValueError("managed retention requires openat2 on x86_64 or aarch64")
    flags = managed.DIRECTORY if directory else os.O_PATH | os.O_NOFOLLOW | os.O_CLOEXEC
    how = OpenHow(flags, 0, RESOLVE_BENEATH | RESOLVE_NO_SYMLINKS | RESOLVE_NO_XDEV)
    fd = SYSCALL(SYS_OPENAT2, parent, ctypes.c_char_p(os.fsencode(name)),
                 ctypes.byref(how), ctypes.c_size_t(ctypes.sizeof(how)))
    if fd < 0:
        error = ctypes.get_errno()
        if error == errno.EXDEV:
            raise ValueError(f"mount boundary: {name!r}")
        raise OSError(error, os.strerror(error), name)
    try:
        info = os.fstat(fd)
        if not stat.S_ISDIR(info.st_mode) and (not stat.S_ISREG(info.st_mode) or info.st_nlink < 1
                                               or (not allow_hardlinks and info.st_nlink != 1)):
            raise ValueError(f"linked or special entry: {name!r}")
        if (info.st_uid != os.geteuid() or info.st_mode & 0o022
                or (stat.S_ISDIR(info.st_mode) and info.st_mode & 0o700 != 0o700)):
            raise ValueError(f"unsafe ownership or permissions: {name!r}")
        yield fd, info
    finally:
        os.close(fd)


def names(directory):
    with os.scandir(directory) as entries:
        result = []
        for entry in entries:
            if len(result) == MAX_ENTRIES:
                raise ValueError("retention directory entry limit reached")
            result.append(entry.name)
    return sorted(result)


@dataclass(frozen=True)
class Fingerprint:
    device: int
    inode: int
    mode: int
    user: int
    group: int
    links: int
    size: int
    blocks: int
    modified_ns: int
    changed_ns: int

    @property
    def identity(self):
        return self.device, self.inode


def stamp(info):
    return Fingerprint(info.st_dev, info.st_ino, info.st_mode, info.st_uid, info.st_gid, info.st_nlink,
                       info.st_size, info.st_blocks, info.st_mtime_ns, info.st_ctime_ns)


def match_entry(parent, name, expected):
    if stamp(os.stat(name, dir_fd=parent, follow_symlinks=False)) != expected:
        raise ValueError(f"entry changed during retention: {name!r}")


@dataclass
class Entry:
    fingerprint: Fingerprint
    children: dict | None


def inspect_tree(directory):
    """Inspect every entry before an entire job can be quarantined."""
    totals = {"entries": 0, "logical_file_bytes": 0, "allocated_file_bytes": 0}
    inventory = hashlib.sha256()
    links = {}

    def inspect(fd, depth):
        if depth > MAX_DEPTH:
            raise ValueError("retention tree depth limit reached")
        initial = stamp(os.fstat(fd))
        children = {}
        for name in names(fd):
            totals["entries"] += 1
            if totals["entries"] > MAX_ENTRIES:
                raise ValueError("retention tree entry limit reached")
            with child(fd, name, allow_hardlinks=True) as (_, info):
                fingerprint = stamp(info)
                inventory.update(repr((depth, name, fingerprint)).encode())
                if stat.S_ISDIR(info.st_mode):
                    with child(fd, name, directory=True) as (opened, current):
                        if stamp(current) != fingerprint:
                            raise ValueError(f"directory changed during retention: {name!r}")
                        children[name] = inspect(opened, depth + 1)
                else:
                    if info.st_nlink == 1 or fingerprint.identity not in links:
                        totals["logical_file_bytes"] += info.st_size
                        totals["allocated_file_bytes"] += info.st_blocks * 512
                    if info.st_nlink > 1:
                        recorded, observed = links.get(fingerprint.identity, (fingerprint, 0))
                        if recorded != fingerprint:
                            raise ValueError(f"hardlink changed during retention: {name!r}")
                        links[fingerprint.identity] = (recorded, observed + 1)
                    children[name] = Entry(fingerprint, None)
                match_entry(fd, name, fingerprint)
        if stamp(os.fstat(fd)) != initial:
            raise ValueError("directory metadata changed during retention")
        return Entry(initial, children)

    tree = inspect(directory, 0)
    if any(recorded.links != observed for recorded, observed in links.values()):
        raise ValueError("a hardlink points outside the managed job")
    return tree, {**totals, "tree_sha256": inventory.hexdigest()}, {
        identity: recorded for identity, (recorded, _) in links.items()
    }


def remove_contents(directory, snapshot, removed, links):
    if stamp(os.fstat(directory)) != snapshot.fingerprint or names(directory) != list(snapshot.children):
        raise ValueError("quarantined directory changed before removal")
    for name, entry in snapshot.children.items():
        identity = entry.fingerprint.identity
        expected = links.get(identity, entry.fingerprint)
        with child(directory, name, directory=entry.children is not None, allow_hardlinks=True) as (fd, info):
            if stamp(info) != expected:
                raise ValueError(f"quarantined entry changed before removal: {name!r}")
            if entry.children is None:
                match_entry(directory, name, expected)
                os.unlink(name, dir_fd=directory)
                current = stamp(os.fstat(fd))
                if current != replace(expected, links=expected.links - 1, changed_ns=current.changed_ns):
                    raise ValueError(f"file changed during removal: {name!r}")
                if info.st_nlink == 1:
                    removed["logical_file_bytes"] += info.st_size
                    removed["allocated_file_bytes"] += info.st_blocks * 512
                else:
                    links[identity] = current
            else:
                remove_contents(fd, entry, removed, links)
                match_entry(directory, name, stamp(os.fstat(fd)))
                os.rmdir(name, dir_fd=directory)
    os.fsync(directory)


def require_identity(value):
    if (type(value) is not list or len(value) != 3 or type(value[0]) is not int or value[0] < 0
            or type(value[1]) is not int or value[1] < 1
            or type(value[2]) is not str or not re.fullmatch("[1-9][0-9]*", value[2])):
        raise ValueError("invalid recorded Linux directory identity")


def same_identity(fd, expected, same_boot):
    require_identity(expected)
    current = managed.build_closure.directory_identity(fd)
    # Device and mount IDs can change at reboot. Check both live mounts via
    # openat2 and the root marker, and match the recorded ext4 inode here.
    return current == expected if same_boot else current[1] == expected[1]


def check_publication(root, root_fd, completed, same_boot):
    published = completed["artifact_directory"]
    destination = Path(completed["artifact_destination"])
    expected = completed["sha256"]
    if (not destination.is_absolute() or destination.anchor != "/" or not destination.name
            or ".." in destination.parts or destination.is_relative_to(root)
            or type(expected) is not dict or set(expected) != set(managed.ARTIFACTS)
            or any(type(value) is not str or not SHA256.fullmatch(value) for value in expected.values())
            or type(published) is not dict or published.get("path") != str(destination)):
        raise ValueError("invalid completed artifact publication")
    fd = managed.open_directory(destination)
    try:
        filesystem = managed.external_filesystem(root_fd, fd)
        if filesystem == "ext4":
            managed.core.fields(published, "path", "directory")
            if managed.build_supervision.is_wsl() or not same_identity(fd, published["directory"], same_boot):
                raise ValueError("published ext4 package identity does not match")
        elif filesystem in ("9p", "drvfs"):
            managed.core.fields(published, "path", "windows")
            receipt = published["windows"]
            managed.core.fields(receipt, "path", "directory", "sha256")
            native_path = managed.windows_path(destination)
            if (receipt["path"] != native_path or receipt["sha256"] != expected
                    or not managed.windows_identity(receipt["directory"])
                    or managed.windows_package("verify", native_path, json.dumps(receipt["directory"]),
                                               json.dumps(expected)) != receipt):
                raise ValueError("published Windows package evidence does not match")
        else:
            raise ValueError("unsupported package destination filesystem")
        if managed.verify_artifacts(fd) != expected:
            raise ValueError("published package digests changed")
        managed.verify_path(destination, fd)
    finally:
        os.close(fd)


def check_completed(root, root_fd, job_id, job, root_id, now, boot):
    if set(names(job)) != JOB_ENTRIES:
        raise ValueError("incomplete, retained, or unknown job state")
    started = managed.read_private_file(job, "started.json")
    completed = managed.read_private_file(job, "completed.json")
    invocation = managed.read_private_file(job, "invocation.json")
    terminal = managed.read_private_file(job, "service-status")
    managed.core.fields(started, *JOB_FIELDS)
    managed.core.fields(completed, *JOB_FIELDS, *RESULT_FIELDS)
    managed.core.fields(invocation, "unit", "invocation", "group", "group_identity", "boot", "hierarchy")
    unit = f"horizon-wiiu-build-{job_id}.service"
    if (type(started["schema"]) is not int or started["schema"] != 1 or started["kind"] != managed.JOB_KIND
            or started["root_id"] != root_id or started["job"] != job_id or started["unit"] != unit
            or type(started["boot"]) is not str or not BOOT_ID.fullmatch(started["boot"])
            or type(started["created_ns"]) is not int or type(completed["completed_ns"]) is not int
            or not 0 < started["created_ns"] <= completed["completed_ns"]
            or any(completed[key] != started[key] for key in JOB_FIELDS)
            or completed["cgroup"] not in ("empty", "removed") or completed["invocation"] != invocation
            or invocation["unit"] != unit or invocation["boot"] != started["boot"]
            or type(invocation["invocation"]) is not str or not JOB_ID.fullmatch(invocation["invocation"])
            or type(terminal.get("status")) is not int
            or terminal != {"status": 0, "unit": unit, "invocation": invocation["invocation"]}):
        raise ValueError("managed lifecycle evidence is incomplete or inconsistent")
    if completed["completed_ns"] > now:
        raise ClockRegression("managed completion is dated in the future")
    require_identity(invocation["group_identity"])
    require_identity(invocation["hierarchy"])
    managed.build_closure.group_relative(unit, invocation["group"])
    same_boot = started["boot"] == boot
    require_identity(started["directory"])
    require_identity(started["workspace"])
    job_device, _, job_mount = started["directory"]
    work_device, _, work_mount = started["workspace"]
    if (job_device, job_mount) != (work_device, work_mount):
        raise ValueError("recorded job and workspace mounts differ")
    with child(job, "workspace", directory=True) as (work, _):
        managed.directory_owner(work, private=True)
        if not same_identity(job, started["directory"], same_boot) or not same_identity(work, started["workspace"], same_boot):
            raise ValueError("completed job or workspace identity changed")
    if same_boot:
        managed.build_closure.verify_closed(unit, invocation)
    check_publication(root, root_fd, completed, same_boot)
    return completed


def clock_check(root_fd, root_id, now, apply):
    marker = ".retention-clock.json"
    pending = marker + ".pending"
    try:
        os.stat(pending, dir_fd=root_fd, follow_symlinks=False)
    except FileNotFoundError:
        pass
    else:
        raise ValueError("interrupted retention clock update requires review")
    try:
        previous = managed.read_private_file(root_fd, marker)
    except FileNotFoundError:
        previous = None
    if previous is not None:
        managed.core.fields(previous, "schema", "root_id", "observed_ns")
        if (type(previous["schema"]) is not int or previous["schema"] != 1 or previous["root_id"] != root_id
                or type(previous["observed_ns"]) is not int or not 0 < previous["observed_ns"] <= now):
            raise ValueError("retention clock moved backwards or recorded state changed")
    if apply:
        data = {"schema": 1, "root_id": root_id, "observed_ns": now}
        managed.create_file(root_fd, pending, (json.dumps(data, sort_keys=True) + "\n").encode())
        os.replace(pending, marker, src_dir_fd=root_fd, dst_dir_fd=root_fd)
        os.fsync(root_fd)


def available_bytes(fd):
    stats = os.fstatvfs(fd)
    if stats.f_frsize <= 0 or stats.f_bavail < 0:
        raise ValueError("guest free-space accounting is unavailable")
    return stats.f_frsize * stats.f_bavail


def inventory(root, root_fd, root_id, now, boot, policy):
    listing = set(names(root_fd))
    decisions = {}
    for name in sorted(listing - ROOT_METADATA):
        if RECEIPT.fullmatch(name):
            continue
        decision = decisions[name] = {"job": name, "action": "retain"}
        if not JOB_ID.fullmatch(name):
            decision["reason"] = "quarantined or unrecognized root entry"
            continue
        if any(path in listing for path in (f".quarantine-{name}", f".reclaim-{name}.intent.json",
                                            f".reclaim-{name}.result.json", f"..reclaim-{name}.intent.json.pending",
                                            f"..reclaim-{name}.result.json.pending")):
            decision["reason"] = "previous removal state requires review"
            continue
        try:
            with child(root_fd, name, directory=True) as (job, _):
                managed.directory_owner(job, private=True)
                completed = check_completed(root, root_fd, name, job, root_id, now, boot)
                tree, usage, _ = inspect_tree(job)
                match_entry(root_fd, name, tree.fingerprint)
                decision.update(usage, completed_ns=completed["completed_ns"], reason="within retention limits")
        except ClockRegression:
            raise
        except ERRORS as error:
            decision["reason"] = str(error)[:900]
    eligible = sorted((decision for decision in decisions.values() if "completed_ns" in decision),
                      key=lambda decision: (decision["completed_ns"], decision["job"]))
    initial = remaining = sum(decision["allocated_file_bytes"] for decision in eligible)
    for decision in eligible:
        expired = now - decision["completed_ns"] >= policy.max_age_hours * NS_PER_HOUR
        if expired or remaining > policy.max_allocated_bytes:
            decision.update(action="remove", reason="age limit" if expired else "allocated byte limit")
            remaining -= decision["allocated_file_bytes"]
    return list(decisions.values()), initial, remaining


def remove_job(root, root_fd, lock, root_id, decision, plan, boot):
    name = decision["job"]
    quarantine = f".quarantine-{name}"
    prefix = f".reclaim-{name}"
    removed = {"logical_file_bytes": 0, "allocated_file_bytes": 0}
    result = {"schema": 1, "root_id": root_id, "run": plan["run"], "job": name, "removed": removed}
    intent_written = False
    try:
        with child(root_fd, name, directory=True) as (job, _):
            now = time.time_ns()
            if now < plan["observed_ns"] or managed.verified_lock(root, root_fd, lock) != root_id:
                raise ValueError("clock or managed root changed during retention")
            completed = check_completed(root, root_fd, name, job, root_id, now, boot)
            tree, usage, _ = inspect_tree(job)
            if usage["tree_sha256"] != decision["tree_sha256"]:
                raise ValueError("managed job changed after the retention plan was recorded")
            managed.write_event(root_fd, prefix + ".intent.json", {
                **result, "decision": decision, "policy": plan["policy"], "eligibility": completed,
                "observed_ns": now,
            })
            intent_written = True
            match_entry(root_fd, name, tree.fingerprint)
            managed.rename_new(root_fd, name, quarantine)
            os.fsync(root_fd)
            # A directory rename changes its ctime. Its contents must still
            # match the complete inventory before any entry is removed.
            snapshot, quarantined, links = inspect_tree(job)
            match_entry(root_fd, quarantine, snapshot.fingerprint)
            renamed = replace(tree.fingerprint, changed_ns=snapshot.fingerprint.changed_ns)
            if snapshot.fingerprint != renamed or quarantined != usage:
                raise ValueError("managed job changed during quarantine")
            if time.time_ns() < now or managed.verified_lock(root, root_fd, lock) != root_id:
                raise ValueError("clock or managed root changed before removal")
            remove_contents(job, snapshot, removed, links)
            match_entry(root_fd, quarantine, stamp(os.fstat(job)))
            os.rmdir(quarantine, dir_fd=root_fd)
            os.fsync(root_fd)
            result["status"] = "removed"
    except ERRORS as error:
        result.update(status="interrupted" if intent_written else "retained", error=str(error)[:900])
    result["finished_ns"] = time.time_ns()
    if intent_written:
        managed.write_event(root_fd, prefix + ".result.json", result)
    return result


def retain(root, policy, *, apply=False):
    with managed.locked_root(root) as (root_fd, lock):
        root_id = managed.verified_lock(root, root_fd, lock)
        if policy is None:
            marker = managed.read_private_file(root_fd, ".managed-root.json")
            if "retention_policy" not in marker:
                return None
            settings = marker["retention_policy"]
            managed.core.fields(settings, "max_age_hours", "max_allocated_bytes")
            policy = Policy(**settings)
        # Check kernel support before a live run writes any state.
        with child(root_fd, ".root.lock"):
            pass
        now = time.time_ns()
        boot = managed.build_closure.boot_id()
        clock_check(root_fd, root_id, now, False)
        decisions, initial, remaining = inventory(root, root_fd, root_id, now, boot, policy)
        plan = {"schema": 1, "root_id": root_id, "boot": boot, "observed_ns": now, "policy": asdict(policy),
                "decisions": decisions, "eligible_allocated_file_bytes": initial,
                "planned_remaining_allocated_file_bytes": remaining}
        if not apply:
            return {**plan, "mode": "dry-run"}
        if time.time_ns() < now:
            raise ClockRegression("clock moved backwards while planning retention")
        clock_check(root_fd, root_id, now, True)
        run = uuid.uuid4().hex
        prefix = f".retention-{run}"
        before = available_bytes(root_fd)
        plan.update(mode="apply", run=run, guest_available_bytes_before=before)
        managed.write_event(root_fd, prefix + ".plan.json", plan)
        outcomes = []
        selected = sorted((decision for decision in decisions if decision["action"] == "remove"),
                          key=lambda decision: (decision["completed_ns"], decision["job"]))
        for decision in selected:
            outcome = remove_job(root, root_fd, lock, root_id, decision, plan, boot)
            outcomes.append(outcome)
            if outcome["status"] != "removed":
                break
        after = available_bytes(root_fd)
        report = {"schema": 1, "root_id": root_id, "run": run, "finished_ns": time.time_ns(),
                  "outcomes": outcomes, "guest_available_bytes_before": before, "guest_available_bytes_after": after,
                  "guest_available_bytes_delta": after - before,
                  "estimated_allocated_file_bytes_unlinked": sum(item["removed"]["allocated_file_bytes"]
                                                                  for item in outcomes),
                  "status": "finished" if all(item["status"] == "removed" for item in outcomes) else "interrupted"}
        managed.write_event(root_fd, prefix + ".result.json", report)
        return {**plan, **report, "plan_receipt": str(root / (prefix + ".plan.json")),
                "result_receipt": str(root / (prefix + ".result.json"))}
