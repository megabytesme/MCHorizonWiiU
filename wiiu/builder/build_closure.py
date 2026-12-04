"""Record and verify one supervised build's cgroup lifecycle."""
import os
from pathlib import Path
import re
import subprocess

from build_supervision import UNIT, cgroup

CGROUP_ROOT = Path("/sys/fs/cgroup")
PROPERTIES = ("Id,LoadState,ActiveState,SubState,Transient,InvocationID,"
              "MainPID,ControlGroup,Delegate,KillMode,Restart")


def unit_state(unit):
    result = subprocess.run(["systemctl", "--user", "show", unit, "--property=" + PROPERTIES],
                            capture_output=True, text=True, timeout=15, check=False)
    values = dict(line.split("=", 1) for line in result.stdout.splitlines() if "=" in line)
    if (result.returncode or values.get("Id") != unit
            or set(values) != set(PROPERTIES.split(","))):
        raise ValueError("cannot confirm the user manager's build unit state")
    return values


def mount_id(fd):
    with open(f"/proc/self/fdinfo/{fd}", encoding="ascii") as stream:
        for line in stream:
            key, _, value = line.partition(":")
            if key == "mnt_id" and value.strip().isdigit():
                return value.strip()
    raise ValueError("kernel mount identity unavailable")


def mount_type(fd, *, with_original_root=False):
    match = mount_id(fd)
    for line in Path("/proc/self/mountinfo").read_text(encoding="utf-8").splitlines():
        mount, filesystem = line.split(" - ", 1)
        fields = mount.split()
        if fields[0] != match:
            continue
        if with_original_root and fields[3] != "/":
            raise ValueError("the directory is on a mounted filesystem subtree")
        return filesystem.split()[0]
    raise ValueError("kernel mount information unavailable")


def directory_identity(fd):
    info = os.fstat(fd)
    return [info.st_dev, info.st_ino, mount_id(fd)]


def boot_id():
    value = Path("/proc/sys/kernel/random/boot_id").read_text(encoding="ascii").strip()
    if not re.fullmatch("[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}", value):
        raise ValueError("invalid kernel boot identity")
    return value


def open_cgroup_root():
    fd = os.open(CGROUP_ROOT, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
    try:
        if mount_type(fd, with_original_root=True) != "cgroup2":
            raise ValueError("managed builds need the full cgroup v2 hierarchy")
        return fd
    except BaseException:
        os.close(fd)
        raise


def group_relative(unit, group):
    path = Path(group)
    if (not path.is_absolute() or path.anchor != "/" or path.name != unit
            or ".." in path.parts or not UNIT.fullmatch(unit)):
        raise ValueError("invalid build service control group")
    return path.relative_to("/")


def open_group(root, relative):
    current = os.dup(root)
    try:
        for part in relative.parts:
            child = os.open(part, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW, dir_fd=current)
            os.close(current)
            current = child
            if mount_id(current) != mount_id(root):
                raise ValueError("build service control group crosses a mount")
        return current
    except BaseException:
        os.close(current)
        raise


def capture(unit):
    """Called by the exact service main process before starting the build."""
    invocation = os.environ.get("INVOCATION_ID", "")
    group = cgroup()
    relative = group_relative(unit, group)
    values = unit_state(unit)
    if (not re.fullmatch("[0-9a-f]{32}", invocation) or values["InvocationID"] != invocation
            or values["MainPID"] != str(os.getpid()) or values["ControlGroup"] != group
            or values["LoadState"] != "loaded" or values["Transient"] != "yes"
            or values["Delegate"] != "no" or values["KillMode"] != "control-group"
            or values["Restart"] != "no"):
        raise ValueError("managed build service identity or cgroup settings differ")
    root = open_cgroup_root()
    try:
        fd = open_group(root, relative)
        try:
            return {"unit": unit, "invocation": invocation, "group": group,
                    "group_identity": directory_identity(fd), "boot": boot_id(),
                    "hierarchy": directory_identity(root)}
        finally:
            os.close(fd)
    finally:
        os.close(root)


def verify_closed(unit, invocation):
    """Require the tracked workspace's systemd invocation to be gone or stopped."""
    if (invocation["unit"] != unit or not re.fullmatch("[0-9a-f]{32}", invocation["invocation"])
            or invocation["boot"] != boot_id()):
        raise ValueError("recorded build invocation cannot be verified on this boot")
    relative = group_relative(unit, invocation["group"])
    values = unit_state(unit)
    if (values["ActiveState"] != "inactive" or values["SubState"] != "dead"
            or values["MainPID"] != "0"):
        raise ValueError("build service is still active or failed")
    # systemd may collect a successful transient unit before this query. In
    # that case require an absent cgroup as well as the explicit not-found reply.
    collected = values["LoadState"] == "not-found"
    if collected:
        if values["InvocationID"] or values["ControlGroup"] or values["Transient"] != "no":
            raise ValueError("unexpected properties for the collected build service")
    elif (values["LoadState"] != "loaded" or values["Transient"] != "yes"
          or values["InvocationID"] != invocation["invocation"]
          or values["ControlGroup"] not in ("", invocation["group"])
          or values["Delegate"] != "no" or values["KillMode"] != "control-group"
          or values["Restart"] != "no"):
        raise ValueError("inactive service does not match the build invocation")
    root = open_cgroup_root()
    try:
        if directory_identity(root) != invocation["hierarchy"]:
            raise ValueError("build cgroup hierarchy changed")
        try:
            fd = open_group(root, relative)
        except FileNotFoundError:
            return "removed"
        try:
            if collected or directory_identity(fd) != invocation["group_identity"]:
                raise ValueError("build cgroup identity changed")
            events = os.open("cgroup.events", os.O_RDONLY | os.O_NOFOLLOW, dir_fd=fd)
            with os.fdopen(events, encoding="ascii") as stream:
                populated = [line.split() for line in stream if line.startswith("populated ")]
            if populated != [["populated", "0"]]:
                raise ValueError("build cgroup is not verifiably empty")
            return "empty"
        finally:
            os.close(fd)
    finally:
        os.close(root)
