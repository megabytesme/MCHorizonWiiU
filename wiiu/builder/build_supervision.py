"""Route heavyweight WSL builder commands through storage supervision."""
import argparse
import json
import os
from pathlib import Path
import re
import socket
import stat
import struct
import subprocess
import sys

from storage_preflight import ROOT, is_wsl

UNIT = re.compile(r"horizon-wiiu-build-[0-9a-f]{32}\.service")
RESERVE = 1024**3
NEEDS_SUPERVISOR = 10


def cgroup(pid="self"):
    for line in Path(f"/proc/{pid}/cgroup").read_text(encoding="utf-8").splitlines():
        if line.startswith("0::/"):
            return line[3:]
    raise ValueError("build storage supervision requires systemd with cgroup v2")


def unit_properties(unit):
    result = subprocess.run(["systemctl", "--user", "show", unit,
                             "--property=Id,InvocationID,Transient,MainPID,ControlGroup"],
                            capture_output=True, text=True, timeout=15, check=False)
    values = dict(line.split("=", 1) for line in result.stdout.splitlines() if "=" in line)
    if result.returncode or values.get("Id") != unit or values.get("Transient") != "yes":
        raise ValueError("cannot verify the transient build supervisor")
    return values


def scope_address(unit):
    # An abstract socket is bound to the live service and also works inside
    # the isolated build's private user and mount namespaces.
    return "\0" + unit


def scope_peer(connection):
    credentials = struct.Struct("3i")
    return credentials.unpack(connection.getsockopt(socket.SOL_SOCKET, socket.SO_PEERCRED, credentials.size))


def path_scope(resolved, ancestor, status):
    return [status.st_dev, status.st_ino, str(resolved.relative_to(ancestor))]


def existing_ancestor(resolved):
    probe = resolved
    while True:
        try:
            return probe, probe.stat()
        except FileNotFoundError:
            if probe == probe.parent:
                raise
            probe = probe.parent


def common_paths():
    home = Path.home()
    return [Path("/tmp"), Path("/var/tmp"), Path("/usr/tmp"), Path.cwd(),
            *(Path(os.environ[name]) for name in ("TMPDIR", "TEMP", "TMP") if os.environ.get(name)),
            Path(os.environ.get("CARGO_HOME") or home / ".cargo"),
            Path(os.environ.get("RUSTUP_HOME") or home / ".rustup")]


def needs_supervisor(paths, force=False):
    if not force and not is_wsl():
        return False
    try:
        group = cgroup()
        unit = Path(group).name
        if not UNIT.fullmatch(unit):
            return True
        values = unit_properties(unit)
        invocation = values["InvocationID"]
        main_pid = int(values["MainPID"])
        if (values["ControlGroup"] != group or main_pid <= 0 or
                not re.fullmatch(r"[0-9a-f]{32}", invocation) or cgroup(main_pid) != group):
            raise ValueError("cannot verify the current build supervisor invocation")
        with socket.socket(socket.AF_UNIX, socket.SOCK_SEQPACKET) as client:
            # The supervisor may be finishing a periodic Windows query.
            client.settimeout(20)
            client.connect(scope_address(unit))
            pid, uid, _ = scope_peer(client)
            if pid != main_pid or uid != os.getuid():
                raise ValueError("storage scope socket is not owned by the current build supervisor")
            scope = json.loads(client.recv(65536))
        if scope["invocation"] != invocation:
            raise ValueError("storage scope belongs to a different build supervisor invocation")
        covered = {tuple(entry["identity"]) for entry in scope["paths"] if entry["minimum"] >= RESERVE}
        for path in paths:
            resolved = Path(path).resolve()
            ancestor, status = existing_ancestor(resolved)
            if not stat.S_ISDIR(status.st_mode):
                raise ValueError(f"supervised build path is not a directory: {ancestor}")
            if tuple(path_scope(resolved, ancestor, status)) not in covered:
                raise ValueError(f"storage path is outside the current build supervisor's coverage: {path}")
    except (OSError, ValueError, TypeError, KeyError, RuntimeError, subprocess.SubprocessError) as error:
        raise ValueError(f"cannot verify build storage supervision: {error}") from error
    return False


def start(paths, command):
    options = [item for path in paths for item in ("--check-path", str(Path(path).absolute()), str(RESERVE))]
    executable = sys.executable
    os.execv(executable, [executable, "-B", str(ROOT / "tools/wiiu_build_supervisor.py"),
                          *options, "--", *command])


def guard(script, argv, paths, *, force=False):
    paths = [*paths, *common_paths()]
    if needs_supervisor(paths, force):
        start(paths, [sys.executable, "-B", str(Path(script).resolve()), *argv])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--force", action="store_true")
    parser.add_argument("--start", action="store_true")
    parser.add_argument("--path", action="append", type=Path, default=[])
    parser.add_argument("command", nargs=argparse.REMAINDER)
    args = parser.parse_args()
    paths = [*args.path, *common_paths()]
    try:
        if not needs_supervisor(paths, args.force):
            return 0
        if not args.start:
            return NEEDS_SUPERVISOR
        if len(args.command) < 2 or args.command[0] != "--":
            parser.error("--start requires a command after --")
        start(paths, args.command[1:])
    except (OSError, ValueError) as error:
        print(f"Build supervisor: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
