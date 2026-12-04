#!/usr/bin/env python3
"""Build hosted Nightly in a fresh, managed Linux workspace."""
import argparse
from contextlib import ExitStack, contextmanager
import ctypes
import fcntl
import json
import os
from pathlib import Path
import shutil
import stat
import subprocess
import sys
import time
import uuid

import wiiu_build_supervisor as supervisor
import build_closure
import build_supervision
import core
import native
import rpx
from project_scratch import DIRECTORY, create_file, open_directory

ROOT_KIND = "mchorizonwiiu-managed-build-root"
JOB_KIND = "hosted-nightly-fixed-path"
ARTIFACTS = (*native.HOSTED_PACKAGES, "build-record.json", "code-heap.json")
FILE_FLAGS = os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK | os.O_CLOEXEC


def write_event(directory, name, value):
    pending = f".{name}.pending"
    create_file(directory, pending, (json.dumps(value, sort_keys=True) + "\n").encode())
    rename_new(directory, pending, name)
    os.fsync(directory)


def read_private_file(directory, name):
    fd = open_regular(directory, name)
    with os.fdopen(fd, "rb") as stream:
        info = os.fstat(stream.fileno())
        if stat.S_IMODE(info.st_mode) & 0o022 or info.st_size > 128 * 1024:
            raise ValueError(f"invalid managed build metadata: {name}")
        value = core.parse_json(stream.read(128 * 1024 + 1))
        if type(value) is not dict:
            raise ValueError(f"invalid managed build metadata: {name}")
        return value


def open_regular(directory, name):
    fd = os.open(name, FILE_FLAGS, dir_fd=directory)
    try:
        info = os.fstat(fd)
        if (not stat.S_ISREG(info.st_mode) or info.st_uid != os.geteuid() or info.st_nlink != 1
                or build_closure.mount_id(fd) != build_closure.mount_id(directory)):
            raise ValueError(f"expected an owned regular file on the directory mount: {name}")
        return fd
    except BaseException:
        os.close(fd)
        raise


def directory_owner(fd, *, private=False):
    info = os.fstat(fd)
    excluded = 0o077 if private else 0o022
    if info.st_uid != os.geteuid() or info.st_mode & excluded:
        raise ValueError("managed build directories need current-user ownership and safe permissions")


def provision(root, *, retention_policy=None):
    """Create a managed root. mkdir must fail for every existing target."""
    if not root.is_absolute() or not root.name or ".." in root.parts:
        raise ValueError("supply a new absolute managed workspace root")
    core.isolated(root)
    with ExitStack() as stack:
        parent = open_directory(root.parent)
        stack.callback(os.close, parent)
        if build_closure.mount_type(parent, with_original_root=True) != "ext4":
            raise ValueError("managed workspace roots require an ext4 mount")
        os.mkdir(root.name, 0o700, dir_fd=parent)
        fd = os.open(root.name, DIRECTORY, dir_fd=parent)
        stack.callback(os.close, fd)
        directory_owner(fd, private=True)
        create_file(fd, ".root.lock", b"")
        marker = {"schema": 1, "kind": ROOT_KIND, "root_id": uuid.uuid4().hex, "path": str(root),
                  "directory_inode": os.fstat(fd).st_ino,
                  "lock_inode": os.stat(".root.lock", dir_fd=fd, follow_symlinks=False).st_ino}
        if retention_policy is not None:
            marker["retention_policy"] = retention_policy
        write_event(fd, ".managed-root.json", marker)
        os.fsync(parent)


def verify_path(path, fd):
    checked = open_directory(path)
    try:
        if build_closure.directory_identity(checked) != build_closure.directory_identity(fd):
            raise ValueError(f"managed build path identity changed: {path}")
    finally:
        os.close(checked)


def external_filesystem(root, directory):
    """Identify an external filesystem view without accepting a hidden ancestor."""
    # A bind mount of a descendant can hide the managed root from '..'.
    # Require a view rooted at the full filesystem before walking ancestors.
    filesystem = build_closure.mount_type(directory, with_original_root=True)
    current_mount = build_closure.mount_id(directory)
    root_info = os.fstat(root)
    current = os.dup(directory)
    try:
        for _ in range(256):
            info = os.fstat(current)
            if os.path.samestat(info, root_info):
                raise ValueError("artifact destination belongs to the managed workspace filesystem subtree")
            parent = os.open("..", DIRECTORY, dir_fd=current)
            os.close(current)
            current = parent
            parent_mount = build_closure.mount_id(parent)
            if parent_mount != current_mount:
                build_closure.mount_type(parent, with_original_root=True)
                current_mount = parent_mount
            elif os.path.samestat(info, os.fstat(parent)):
                return filesystem
        raise ValueError("could not prove the artifact destination is outside the managed workspace root")
    finally:
        os.close(current)


@contextmanager
def locked_root(root):
    with ExitStack() as stack:
        directory = open_directory(root)
        stack.callback(os.close, directory)
        directory_owner(directory, private=True)
        if build_closure.mount_type(directory, with_original_root=True) != "ext4":
            raise ValueError("managed workspace roots require an ext4 mount")
        lock = open_regular(directory, ".root.lock")
        stack.callback(os.close, lock)
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError as error:
            raise ValueError(f"managed workspace root is busy: {root}") from error
        verified_lock(root, directory, lock)
        yield directory, lock


def verified_lock(root, directory, lock):
    verify_path(root, directory)
    directory_owner(directory, private=True)
    marker = read_private_file(directory, ".managed-root.json")
    locked = os.fstat(lock)
    current = os.stat(".root.lock", dir_fd=directory, follow_symlinks=False)
    fields = {"schema", "kind", "root_id", "path", "directory_inode", "lock_inode"}
    if (set(marker) - {"retention_policy"} != fields
            or type(marker["schema"]) is not int or marker["schema"] != 1 or marker["kind"] != ROOT_KIND
            or marker.get("path") != str(root)
            or marker.get("directory_inode") != os.fstat(directory).st_ino
            or marker.get("lock_inode") != locked.st_ino or not os.path.samestat(locked, current)
            or locked.st_nlink != 1 or stat.S_IMODE(locked.st_mode) != 0o600
            or not isinstance(marker.get("root_id"), str)
            or uuid.UUID(hex=marker["root_id"]).hex != marker["root_id"]):
        raise ValueError("managed root or lock identity changed")
    return marker["root_id"]


def rename_new(parent, stage, name):
    """Publish a staged entry atomically without replacing a destination."""
    libc = ctypes.CDLL(None, use_errno=True)
    if not hasattr(libc, "renameat2"):
        raise ValueError("managed artifact publication requires renameat2")
    libc.renameat2.argtypes = (ctypes.c_int, ctypes.c_char_p, ctypes.c_int,
                               ctypes.c_char_p, ctypes.c_uint)
    rename_noreplace = 1
    if libc.renameat2(parent, os.fsencode(stage), parent, os.fsencode(name), rename_noreplace):
        error = ctypes.get_errno()
        raise OSError(error, os.strerror(error), name)


def verify_artifacts(directory):
    with ExitStack() as stack:
        files = {}
        for name in ARTIFACTS:
            fd = open_regular(directory, name)
            stack.callback(os.close, fd)
            files[name] = Path(f"/proc/self/fd/{fd}")
        record = core.parse_json(files["build-record.json"].read_bytes())
        if record.get("kind") != "wiiu-hosted-game-build" or record.get("build") != "passed":
            raise ValueError("expected a successful hosted Nightly build record")
        core.verify_outputs(record, Path(f"/proc/self/fd/{directory}"))
        measured = rpx.read_code_heap(files[native.HOSTED_PACKAGES[0]])
        if measured != record.get("code_heap") or measured != core.parse_json(files["code-heap.json"].read_bytes()):
            raise ValueError("standalone or recorded code heap report differs from the RPX")
        rpx.require_aroma_fit(measured)
        return {name: core.file_digest(path) for name, path in files.items()}


def promote(workspace, destination, parent, job_id):
    expected = verify_artifacts(workspace)
    stage = f".{job_id}.partial"
    os.mkdir(stage, 0o700, dir_fd=parent)
    staged = os.open(stage, DIRECTORY, dir_fd=parent)
    try:
        for name in ARTIFACTS:
            with os.fdopen(open_regular(workspace, name), "rb") as source:
                target = os.open(name, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW | os.O_CLOEXEC,
                                 0o600, dir_fd=staged)
                with os.fdopen(target, "wb") as output:
                    shutil.copyfileobj(source, output)
                    output.flush()
                    os.fsync(output.fileno())
        if verify_artifacts(staged) != expected:
            raise ValueError("destination artifact digests differ from the workspace")
        os.fsync(staged)
        verify_path(destination.parent, parent)
        rename_new(parent, stage, destination.name)
        os.fsync(parent)
        verify_path(destination, staged)
        if verify_artifacts(staged) != expected:
            raise ValueError("published artifact digests differ from the workspace")
        return expected, {"path": str(destination), "directory": build_closure.directory_identity(staged)}
    finally:
        os.close(staged)


def windows_path(path):
    result = subprocess.run(["wslpath", "-w", str(path)], check=True, capture_output=True, text=True, timeout=15)
    return result.stdout.rstrip("\r\n")


def windows_package(operation, destination, *arguments):
    helper = (supervisor.ROOT / "tools/wiiu_host_packages.py").read_text(encoding="utf-8")
    result = subprocess.run(["python.exe", "-I", "-B", "-X", "utf8", "-", operation, destination, *arguments],
                            input=helper, text=True, encoding="utf-8", capture_output=True, timeout=120, check=False)
    if result.returncode:
        raise ValueError(f"Windows package {operation} failed: {result.stderr.strip()[:1000]}")
    response = core.parse_json(result.stdout.encode())
    if type(response) is not dict:
        raise ValueError("invalid Windows package response")
    return response


def windows_identity(value):
    return (type(value) is list and len(value) == 2
            and all(type(part) is int and part > 0 for part in value))


def promote_to_windows(workspace, work_fd, destination, parent, windows, job_id):
    expected = verify_artifacts(work_fd)
    verify_path(destination.parent, parent)
    native_path, native_parent = windows
    receipt = windows_package("publish", native_path, windows_path(workspace),
                              json.dumps(native_parent), job_id, json.dumps(expected))
    if (receipt.get("path") != native_path or receipt.get("sha256") != expected
            or not windows_identity(receipt.get("directory"))):
        raise ValueError("Windows package receipt differs from the expected destination or files")
    # Reopen the Windows publication from Linux as well. Both views must
    # expose the same files before the workspace can be marked complete.
    verify_path(destination.parent, parent)
    directory = open_directory(destination)
    try:
        if verify_artifacts(directory) != expected:
            raise ValueError("published Windows artifacts differ from the workspace")
    finally:
        os.close(directory)
    return expected, {"path": str(destination), "windows": receipt}


def open_destination(root, root_fd, destination, *, require_windows=False):
    if (not destination.is_absolute() or not destination.name or ".." in destination.parts
            or destination.is_relative_to(root)):
        raise ValueError("choose an absolute durable destination outside the managed workspace root")
    core.isolated(destination)
    parent = open_directory(destination.parent)
    try:
        filesystem = external_filesystem(root_fd, parent)
        windows = None
        if require_windows:
            if filesystem not in ("9p", "drvfs"):
                raise ValueError("WSL packages require a Windows host drive destination outside the distro image")
            native_path = windows_path(destination)
            response = windows_package("check", native_path)
            native_parent = response.get("parent")
            if not windows_identity(native_parent):
                raise ValueError("missing Windows package parent identity")
            windows = (native_path, native_parent)
        else:
            directory_owner(parent)
            if filesystem != "ext4":
                raise ValueError("managed artifact destinations currently require an ext4 mount on Linux")
        try:
            os.stat(destination.name, dir_fd=parent, follow_symlinks=False)
        except FileNotFoundError:
            return parent, windows
        raise ValueError(f"artifact destination already exists: {destination}")
    except BaseException:
        os.close(parent)
        raise


def run_build(root, destination, build_command, *, require_windows=False):
    with ExitStack() as stack:
        root_fd, lock = stack.enter_context(locked_root(root))
        root_id = verified_lock(root, root_fd, lock)
        parent, windows_destination = open_destination(root, root_fd, destination, require_windows=require_windows)
        stack.callback(os.close, parent)
        job_id = uuid.uuid4().hex
        unit = "horizon-wiiu-build-" + job_id + ".service"
        job = root / job_id
        workspace = job / "workspace"
        os.mkdir(job_id, 0o700, dir_fd=root_fd)
        os.fsync(root_fd)
        job_fd = os.open(job_id, DIRECTORY, dir_fd=root_fd)
        stack.callback(os.close, job_fd)
        os.mkdir(workspace.name, 0o700, dir_fd=job_fd)
        work_fd = os.open(workspace.name, DIRECTORY, dir_fd=job_fd)
        stack.callback(os.close, work_fd)
        started = {"schema": 1, "kind": JOB_KIND, "root_id": root_id, "job": job_id,
                   "directory": build_closure.directory_identity(job_fd),
                   "workspace": build_closure.directory_identity(work_fd), "unit": unit,
                   "artifact_destination": str(destination), "created_ns": time.time_ns(),
                   "boot": build_closure.boot_id()}
        write_event(job_fd, "started.json", started)
        print(f"Managed build workspace: {job}", file=sys.stderr, flush=True)
        stage = "supervisor"
        try:
            anchors = [supervisor.capture_anchor(path, build_supervision.RESERVE)
                       for path in [workspace, destination.parent, *build_supervision.common_paths()]]
            status = supervisor.run_supervised(30, build_command(workspace), job / "service-status", anchors,
                                               unit=unit, invocation_file=job / "invocation.json")
            if status != 0:
                raise ValueError(f"supervised build exited with status {status}")
            stage = "service closure"
            invocation = read_private_file(job_fd, "invocation.json")
            terminal = read_private_file(job_fd, "service-status")
            expected_terminal = {"status": 0, "unit": unit, "invocation": invocation["invocation"]}
            if terminal != expected_terminal:
                raise ValueError("build start and status belong to different service invocations")
            if invocation["boot"] != started["boot"]:
                raise ValueError("build service ran on a different boot")
            closure = build_closure.verify_closed(unit, invocation)
            stage = "artifact promotion"
            verify_path(job, job_fd)
            verify_path(workspace, work_fd)
            if windows_destination is None:
                digests, published = promote(work_fd, destination, parent, job_id)
            else:
                digests, published = promote_to_windows(
                    workspace, work_fd, destination, parent, windows_destination, job_id,
                )
            stage = "completion"
            verify_path(job, job_fd)
            verify_path(workspace, work_fd)
            if verified_lock(root, root_fd, lock) != root_id:
                raise ValueError("managed workspace root identity changed")
            completed_ns = time.time_ns()
            if completed_ns < started["created_ns"]:
                raise ValueError("clock moved backwards during the build")
            write_event(job_fd, "completed.json", {**started, "completed_ns": completed_ns,
                        "invocation": invocation, "cgroup": closure,
                        "artifact_directory": published, "sha256": digests})
            return destination / "build-record.json"
        except (OSError, ValueError, KeyError, TypeError, subprocess.SubprocessError) as error:
            try:
                write_event(job_fd, "retained.json", {"schema": 1, "stage": stage, "error": str(error)})
            except OSError as report_error:
                raise ValueError(f"{stage}: {error}. Could not record the failure: {report_error}") from error
            raise ValueError(f"{stage}: {error}. Workspace retained at {job}") from error


def build_nightly(args):
    inputs = {"--source": args.source, "--inputs": args.inputs}
    if (args.resources is None) != (args.resource_manifest is None):
        raise ValueError("provide both --resources and --resource-manifest")
    if args.resources is not None:
        inputs.update({"--resources": args.resources, "--resource-manifest": args.resource_manifest})
    options = []
    for option, path in inputs.items():
        path = path.resolve(strict=True)
        if path.is_relative_to(args.root):
            raise ValueError("build inputs must be outside the managed workspace root")
        options.extend((option, str(path)))
    wrapper = supervisor.ROOT / "tools/build_cafe_game_isolated.sh"
    return run_build(args.root, args.destination, lambda workspace: [
        "bash", str(wrapper), "--supervise", "--hosted-nightly", str(workspace), *options,
    ], require_windows=build_supervision.is_wsl())


def add_retention_limits(parser):
    parser.add_argument("--max-age-hours", type=int,
                        help="expire completed jobs at this age in hours")
    parser.add_argument("--max-allocated-bytes", type=int,
                        help="retain at most this many allocated file bytes in eligible completed jobs")


def main():
    from wiiu_build_retention import Policy, retain

    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="operation", required=True)
    setup = commands.add_parser("provision", help="create a new private managed root")
    setup.add_argument("root", type=Path)
    add_retention_limits(setup)
    build = commands.add_parser("build", help="build and publish a hosted Nightly package")
    build.add_argument("--root", required=True, type=Path)
    build.add_argument("--destination", required=True, type=Path)
    build.add_argument("--source", required=True, type=Path)
    build.add_argument("--inputs", required=True, type=Path)
    build.add_argument("--resources", type=Path)
    build.add_argument("--resource-manifest", type=Path)
    retention = commands.add_parser("retain", help="plan or apply retention for completed workspaces")
    retention.add_argument("--root", required=True, type=Path)
    retention.add_argument("--apply", action="store_true", help="apply the plan after writing a durable receipt")
    add_retention_limits(retention)
    args = parser.parse_args()
    try:
        policy = None
        if args.operation in ("provision", "retain"):
            if (args.max_age_hours is None) != (args.max_allocated_bytes is None):
                raise ValueError("provide both --max-age-hours and --max-allocated-bytes")
            if args.max_age_hours is not None:
                policy = Policy(args.max_age_hours, args.max_allocated_bytes)
        if args.operation == "provision":
            settings = None if policy is None else vars(policy)
            provision(args.root, retention_policy=settings)
            return 0
        if args.operation == "retain":
            report = retain(args.root, policy, apply=args.apply)
            if report is None:
                raise ValueError("supply retention limits for a root provisioned without a maintenance policy")
            print(json.dumps(report, sort_keys=True))
            return 2 if report.get("status") == "interrupted" else 0
        print(build_nightly(args), flush=True)
        try:
            report = retain(args.root, None, apply=True)
            if report is not None:
                print(f"Managed retention {report['status']}. Estimated allocated bytes unlinked: "
                      f"{report['estimated_allocated_file_bytes_unlinked']}. Receipt: {report['result_receipt']}",
                      file=sys.stderr)
        except (OSError, ValueError, TypeError, KeyError, subprocess.SubprocessError) as error:
            print(f"Managed retention could not finish: {error}", file=sys.stderr)
        return 0
    except (OSError, ValueError, TypeError, KeyError, subprocess.SubprocessError) as error:
        print(f"Managed build: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
