"""Long-build storage supervisor for a systemd user session.

Usage: python3 tools/wiiu_build_supervisor.py [--interval SECONDS] -- COMMAND...
The command receives no stdin. Output and the command's exit status pass through.
The transient service owns the monitor and build; it never stops units by name.
Use --check-path PATH MIN_BYTES for each output or cache filesystem. MIN_BYTES
is an emergency free-space reserve, separate from initial build requirements.
Filesystem free-space reports cannot prove that a thin-provisioned underlying
volume (including a separate VHD) has sufficient physical backing space.
"""
import argparse
import json
import os
from pathlib import Path
import signal
import socket
import subprocess
import sys
import tempfile
import threading
import time
import uuid

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "wiiu" / "builder"))
from storage_preflight import require_wsl_storage  # noqa: E402
from build_supervision import UNIT, cgroup, existing_ancestor, path_scope, scope_address, scope_peer  # noqa: E402
import build_closure  # noqa: E402


def mount_id(path):
    """Read the kernel mount ID of the opened path, including stacked mounts."""
    fd = os.open(path, os.O_PATH | os.O_CLOEXEC)
    try:
        return build_closure.mount_id(fd)
    finally:
        os.close(fd)


def check_anchor(anchor):
    """Recheck the original anchor and any now-existing destination."""
    path = Path(anchor["path"])
    original = Path(anchor["anchor"])
    try:
        if original.resolve(strict=True) != original:
            raise ValueError(f"storage anchor changed: {original}")
        if original.stat().st_dev != anchor["device"] or mount_id(original) != anchor["mount"]:
            raise ValueError(f"storage mount changed: {original}")
        resolved = path.resolve(strict=False)
        if resolved != Path(anchor["resolved"]):
            raise ValueError(f"storage path changed: {path}")
        try:
            path.stat()
            exists = True
        except FileNotFoundError:
            exists = False
        if anchor["observed"] and not exists:
            raise ValueError(f"storage path disappeared: {path}")
        probe, status = existing_ancestor(resolved)
        if status.st_dev != anchor["device"] or mount_id(probe) != anchor["mount"]:
            raise ValueError(f"storage mount changed: {probe}")
        stats = os.statvfs(probe)
        if (stats.f_frsize <= 0 or not 0 <= stats.f_bfree <= stats.f_blocks
                or not 0 <= stats.f_bavail <= stats.f_bfree):
            raise ValueError(f"invalid filesystem statistics for {probe}")
        available = stats.f_bavail * stats.f_frsize
        if available < anchor["minimum"]:
            raise ValueError(f"{probe} has {available} bytes available (emergency reserve {anchor['minimum']})")
        anchor["observed"] = anchor["observed"] or exists
        return path_scope(resolved, probe, status)
    except (OSError, RuntimeError) as error:
        raise ValueError(f"cannot check storage path {path}: {error}") from error


def capture_anchor(path, minimum):
    if minimum < 0:
        raise ValueError("storage emergency reserve must be nonnegative")
    try:
        path = Path(os.path.abspath(path))
        resolved = path.resolve(strict=False)
        ancestor, status = existing_ancestor(resolved)
        anchor = {"path": str(path), "resolved": str(resolved), "anchor": str(ancestor), "device": status.st_dev,
                  "mount": mount_id(ancestor), "minimum": minimum, "observed": ancestor == resolved}
        check_anchor(anchor)
        return anchor
    except (OSError, RuntimeError) as error:
        raise ValueError(f"cannot anchor storage path {path}: {error}") from error


def identity(unit):
    """Verify this process is the expected transient service's main process."""
    invocation = os.environ.get("INVOCATION_ID", "")
    if len(invocation) != 32 or any(c not in "0123456789abcdef" for c in invocation):
        return False
    result = subprocess.run(["systemctl", "--user", "show", unit,
                             "--property=Id,InvocationID,Transient,MainPID"],
                            capture_output=True, text=True, timeout=15, check=False)
    values = dict(line.split("=", 1) for line in result.stdout.splitlines() if "=" in line)
    return (result.returncode == 0 and values.get("Id") == unit
            and values.get("InvocationID") == invocation and values.get("Transient") == "yes"
            and values.get("MainPID") == str(os.getpid()))


def write_managed_receipt(path, evidence):
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o600)
    with os.fdopen(fd, "w", encoding="ascii") as output:
        json.dump(evidence, output)
        output.flush()
        os.fsync(output.fileno())


def service(unit, interval, command, invocation_file=None):
    try:
        if not identity(unit):
            raise ValueError("cannot verify transient service identity")
        payload = json.loads(sys.stdin.buffer.readline(1024 * 1024))
        environment = payload["environment"]
        anchors = payload["anchors"]
        if not isinstance(environment, dict) or any(not isinstance(k, str) or not isinstance(v, str) for k, v in environment.items()):
            raise ValueError("invalid caller environment")
        for key, value in environment.items():
            if key not in ("INVOCATION_ID", "SYSTEMD_EXEC_PID", "NOTIFY_SOCKET"):
                os.environ[key] = value
        require_wsl_storage()
        for anchor in anchors:
            check_anchor(anchor)
        if invocation_file is not None:
            write_managed_receipt(invocation_file, build_closure.capture(unit))
    except (ValueError, KeyError, TypeError, OSError, subprocess.SubprocessError) as error:
        print(f"Build supervisor: {error}", file=sys.stderr, flush=True)
        return 1
    disconnected = threading.Event()
    def watch_parent():
        try:
            while os.read(0, 4096):
                pass
        finally:
            disconnected.set()
    threading.Thread(target=watch_parent, daemon=True).start()
    try:
        with socket.socket(socket.AF_UNIX, socket.SOCK_SEQPACKET) as listener:
            listener.bind(scope_address(unit))
            listener.listen()
            return monitor(listener, interval, command, anchors, disconnected)
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        print(f"Build supervisor: storage check failed: {error}", file=sys.stderr, flush=True)
        return 1


def report_scope(listener, timeout, group, anchors):
    listener.settimeout(max(0.001, timeout))
    try:
        peer, _ = listener.accept()
    except TimeoutError:
        return
    with peer:
        pid, uid, _ = scope_peer(peer)
        try:
            if uid != os.getuid() or cgroup(pid) != group:
                return
        except FileNotFoundError:
            return
        scope = {"invocation": os.environ["INVOCATION_ID"],
                 "paths": [{"identity": check_anchor(anchor), "minimum": anchor["minimum"]}
                           for anchor in anchors]}
        peer.settimeout(0.2)
        try:
            peer.sendall(json.dumps(scope).encode())
        except (BrokenPipeError, ConnectionResetError, TimeoutError):
            pass


def monitor(listener, interval, command, anchors, disconnected):
    group = cgroup()
    try:
        child = subprocess.Popen(command, stdin=subprocess.DEVNULL)
    except OSError as error:
        print(f"Build supervisor: cannot start command: {error}", file=sys.stderr, flush=True)
        return 127
    deadline = time.monotonic() + interval
    while True:
        if disconnected.is_set():
            print("Build supervisor: caller disconnected", file=sys.stderr, flush=True)
            return 130
        status = child.poll()
        if status is not None:
            return status if status >= 0 else 128 - status
        if time.monotonic() >= deadline:
            require_wsl_storage()
            for anchor in anchors:
                check_anchor(anchor)
            deadline = time.monotonic() + interval
        report_scope(listener, min(0.2, deadline - time.monotonic()), group, anchors)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--interval", type=float, default=30)
    parser.add_argument("--check-path", nargs=2, action="append", default=[], metavar=("PATH", "MIN_BYTES"))
    parser.add_argument("--service-unit", help=argparse.SUPPRESS)
    parser.add_argument("--status-file", help=argparse.SUPPRESS)
    parser.add_argument("--invocation-file", type=Path, help=argparse.SUPPRESS)
    parser.add_argument("command", nargs=argparse.REMAINDER)
    args = parser.parse_args()
    command = args.command
    if command and command[0] == "--":
        command = command[1:]
    if not command or not 0 < args.interval < float("inf"):
        parser.error("a command and positive finite interval are required")
    if args.service_unit:
        if not args.status_file:
            parser.error("service status channel missing")
        status = service(args.service_unit, args.interval, command, args.invocation_file)
        try:
            if args.invocation_file is None:
                with open(args.status_file, "x", encoding="ascii") as output:
                    output.write(str(status))
            else:
                write_managed_receipt(args.status_file, {"status": status, "unit": args.service_unit,
                                      "invocation": os.environ.get("INVOCATION_ID")})
        except OSError as error:
            print(f"Build supervisor: cannot record status: {error}", file=sys.stderr, flush=True)
            return 1
        return status
    try:
        anchors = [capture_anchor(path, int(minimum)) for path, minimum in args.check_path]
    except ValueError as error:
        print(f"Build supervisor: {error}", file=sys.stderr)
        return 1
    with tempfile.TemporaryDirectory(prefix="horizon-build-supervisor-") as directory:
        return run_supervised(args.interval, command, Path(directory) / "status", anchors)


def run_supervised(interval, command, status_file, anchors, *, unit=None, invocation_file=None):
    unit = unit or "horizon-wiiu-build-" + uuid.uuid4().hex + ".service"
    if not UNIT.fullmatch(unit):
        raise ValueError("invalid transient build service name")
    manager_options = [] if invocation_file is None else ["--expand-environment=no", "--property=UMask=0077"]
    argv = ["systemd-run", "--user", "--quiet", "--wait", "--pipe", "--unit=" + unit,
            "--property=KillMode=control-group", "--property=Type=exec",
            "--property=Delegate=no", "--property=Restart=no",
            *manager_options, "--same-dir", sys.executable, "-B", str(Path(__file__).resolve()),
            "--service-unit", unit, "--status-file", str(status_file), "--interval", str(interval)]
    if invocation_file is not None:
        argv.extend(["--invocation-file", str(invocation_file)])
    argv.extend(["--", *command])
    try:
        runner = subprocess.Popen(argv, stdin=subprocess.PIPE, start_new_session=True, bufsize=0)
        interrupted = [0]
        def interrupt(signum, _frame):
            interrupted[0] = signum
            runner.stdin.close()
        previous = {sig: signal.signal(sig, interrupt) for sig in (signal.SIGINT, signal.SIGTERM, signal.SIGHUP)}
        try:
            try:
                payload = (json.dumps({"environment": dict(os.environ), "anchors": anchors}) + "\n").encode()
                if runner.stdin.write(payload) != len(payload):
                    raise BrokenPipeError("incomplete build supervisor request")
            except (OSError, ValueError) as error:
                runner.stdin.close()
                runner.wait()
                if interrupted[0]:
                    return 128 + interrupted[0]
                print(f"Build supervisor: could not send service request: {error}", file=sys.stderr)
                return 1
            status = runner.wait()
            if interrupted[0]:
                return 128 + interrupted[0]
            try:
                recorded = status_file.read_text(encoding="ascii")
                if invocation_file is None:
                    result = int(recorded) if recorded.isascii() and recorded.isdecimal() else -1
                else:
                    result = json.loads(recorded)["status"]
                if type(result) is not int or not 0 <= result <= 255:
                    raise ValueError("invalid status")
            except (OSError, ValueError, KeyError, TypeError) as error:
                print(f"Build supervisor: missing or invalid service status: {error}", file=sys.stderr)
                return 1
            # A successful build does not override a failed systemd transport.
            return result if result else (0 if status == 0 else 1)
        finally:
            for sig, handler in previous.items():
                signal.signal(sig, handler)
            if not runner.stdin.closed:
                try:
                    runner.stdin.close()
                except BrokenPipeError:
                    pass
    except OSError as error:
        print(f"Build supervisor: systemd user service unavailable: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
