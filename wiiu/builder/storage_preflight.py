"""Read-only WSL build preflight. Native Linux keeps normal path checks.

WSL must expose Windows `python.exe` on PATH (normally via WSL interop's
Windows PATH integration). The host doctor is passed via stdin, so the checkout
need not be accessible through a Windows drive letter or UNC path.
"""
import json
import os
from pathlib import Path
import subprocess
import sys

GIB = 1024 ** 3
ROOT = Path(__file__).resolve().parents[2]


def is_wsl():
    try:
        release = os.uname().release.casefold()
    except OSError as error:
        raise ValueError(f"cannot determine whether this is WSL: {error}") from error
    return "microsoft" in release or bool(os.environ.get("WSL_DISTRO_NAME"))


def require_wsl_storage():
    if not is_wsl():
        return
    distribution = os.environ.get("WSL_DISTRO_NAME")
    if not distribution or not distribution.strip():
        raise ValueError("WSL distribution identity is unavailable; start the build inside the selected WSL distribution")
    try:
        stats = os.statvfs("/")
        if (stats.f_frsize <= 0 or not 0 <= stats.f_bfree <= stats.f_blocks
                or not 0 <= stats.f_bavail <= stats.f_bfree):
            raise ValueError("invalid guest root filesystem statistics")
        used = (stats.f_blocks - stats.f_bfree) * stats.f_frsize
        available = stats.f_bavail * stats.f_frsize
        doctor = (ROOT / "tools/wiiu_storage_doctor.py").read_text(encoding="utf-8")
        result = subprocess.run(["python.exe", "-", "--host-only", "--distribution", distribution],
                                input=doctor, capture_output=True, text=True, timeout=15, check=False)
        if result.returncode:
            raise ValueError("Windows host storage query failed: " + result.stdout[:1000])
        host = json.loads(result.stdout)
        if (not isinstance(host, dict) or host.get("distribution") != distribution
                or host.get("status") not in ("ok", "warning", "stop")
                or type(host.get("volume_free_bytes")) is not int
                or host["volume_free_bytes"] < 0):
            raise ValueError("invalid Windows host storage response or distribution mismatch")
        free = host["volume_free_bytes"]
        if free < 15 * GIB or host["status"] == "stop":
            raise ValueError(f"WSL backing volume has only {free / GIB:.1f} GiB free (minimum 15 GiB)")
        if available < 15 * GIB:
            raise ValueError(f"WSL guest root has only {available / GIB:.1f} GiB available (minimum 15 GiB)")
        if used >= 200 * GIB:
            raise ValueError(f"WSL guest root uses {used / GIB:.1f} GiB (critical at 200 GiB; stop at 220 GiB)")
        if free < 30 * GIB or available < 30 * GIB or used >= 160 * GIB:
            print(f"WSL storage warning: host free {free / GIB:.1f} GiB; guest root used {used / GIB:.1f} GiB, available {available / GIB:.1f} GiB", file=sys.stderr)
    except (OSError, subprocess.SubprocessError, UnicodeError, json.JSONDecodeError) as error:
        raise ValueError("WSL storage preflight failed; enable WSL Windows interop and make Windows python.exe available on WSL PATH, then retry: " + str(error)) from error


def main():
    try:
        require_wsl_storage()
    except ValueError as error:
        print(f"Storage preflight failed: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
