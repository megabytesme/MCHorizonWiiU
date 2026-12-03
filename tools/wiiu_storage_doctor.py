#!/usr/bin/env python3
"""Read-only WSL backing-volume space report for the Wii U builder.

WSL is invoked only with --guest, which may start the distribution.
"""
import argparse
import ctypes
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys

GIB = 1024 ** 3
HOST_WARNING = 30 * GIB
HOST_STOP = 15 * GIB
GUEST_WARNING = 160 * GIB
GUEST_CRITICAL = 200 * GIB
GUEST_STOP = 220 * GIB
LXSS = r"Software\Microsoft\Windows\CurrentVersion\Lxss"


def allocated_file_bytes(path):
    """Return Windows' physical storage size, excluding sparse-file holes."""
    if sys.platform != "win32":
        raise OSError("allocated file size requires Windows")
    from ctypes import wintypes
    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    size = kernel.GetCompressedFileSizeW
    size.argtypes = (wintypes.LPCWSTR, ctypes.POINTER(wintypes.DWORD))
    size.restype = wintypes.DWORD
    high = wintypes.DWORD()
    ctypes.set_last_error(0)
    low = size(str(path), ctypes.byref(high))
    error = ctypes.get_last_error()
    if low == 0xffffffff and error:
        raise ctypes.WinError(error)
    return (high.value << 32) | low



def virtual_disk_capacity(path):
    """Query VHDX virtual size using a read-only Windows virtual-disk handle."""
    if sys.platform != "win32":
        raise OSError("virtual disk capacity requires Windows")
    from ctypes import wintypes

    class Guid(ctypes.Structure):
        _fields_ = [("data1", wintypes.DWORD), ("data2", wintypes.WORD),
                    ("data3", wintypes.WORD), ("data4", ctypes.c_ubyte * 8)]

    class StorageType(ctypes.Structure):
        _fields_ = [("device", wintypes.DWORD), ("vendor", Guid)]

    class OpenParameters(ctypes.Structure):
        _fields_ = [("version", wintypes.DWORD), ("rw_depth", wintypes.DWORD)]

    class Size(ctypes.Structure):
        _fields_ = [("virtual", ctypes.c_uint64), ("physical", ctypes.c_uint64),
                    ("block", wintypes.DWORD), ("sector", wintypes.DWORD)]

    class Info(ctypes.Structure):
        _fields_ = [("version", wintypes.DWORD), ("size", Size)]

    disk = ctypes.WinDLL("virtdisk", use_last_error=True)
    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    open_disk = disk.OpenVirtualDisk
    open_disk.argtypes = (ctypes.POINTER(StorageType), wintypes.LPCWSTR, wintypes.DWORD,
                          wintypes.DWORD, ctypes.POINTER(OpenParameters), ctypes.POINTER(wintypes.HANDLE))
    open_disk.restype = wintypes.DWORD
    get_info = disk.GetVirtualDiskInformation
    get_info.argtypes = (wintypes.HANDLE, ctypes.POINTER(wintypes.ULONG), ctypes.POINTER(Info),
                         ctypes.POINTER(wintypes.ULONG))
    get_info.restype = wintypes.DWORD
    kernel.CloseHandle.argtypes = (wintypes.HANDLE,)
    kernel.CloseHandle.restype = wintypes.BOOL
    # VHDX, Microsoft provider; version 1 with RWDepth=0 requests no writes.
    storage = StorageType(3, Guid(0xec984aec, 0xa0f9, 0x47e9,
                                  (ctypes.c_ubyte * 8)(0x90, 0x1f, 0x71, 0x41, 0x5a, 0x66, 0x34, 0x5b)))
    params = OpenParameters(1, 0)
    handle = wintypes.HANDLE()
    error = open_disk(ctypes.byref(storage), str(path), 0x00080000, 0,
                      ctypes.byref(params), ctypes.byref(handle))
    if error:
        raise OSError(f"OpenVirtualDisk read-only GET_INFO failed (Windows error {error}): {ctypes.FormatError(error).strip()}")
    try:
        info = Info()
        info.version = 1  # GET_VIRTUAL_DISK_INFO_SIZE
        size = wintypes.ULONG(ctypes.sizeof(info))
        error = get_info(handle, ctypes.byref(size), ctypes.byref(info), None)
        if error:
            raise OSError(f"GetVirtualDiskInformation failed (Windows error {error}): {ctypes.FormatError(error).strip()}")
        if info.size.virtual <= 0:
            raise OSError("GetVirtualDiskInformation returned an invalid virtual capacity")
        return info.size.virtual
    finally:
        kernel.CloseHandle(handle)

def host_level(free):
    if free < HOST_STOP:
        return "stop"
    if free < HOST_WARNING:
        return "warning"
    return "ok"


def guest_level(used):
    if used >= GUEST_STOP:
        return "stop"
    if used >= GUEST_CRITICAL:
        return "critical"
    if used >= GUEST_WARNING:
        return "warning"
    return "ok"


def discover_ubuntu_vhd(distribution=None):
    """Return the sole registered Ubuntu WSL2 VHD, or fail closed."""
    if sys.platform != "win32":
        raise OSError("WSL registry discovery requires Windows")
    import winreg

    candidates = []
    with winreg.OpenKey(winreg.HKEY_CURRENT_USER, LXSS) as root:
        count = winreg.QueryInfoKey(root)[0]
        for index in range(count):
            name = winreg.EnumKey(root, index)
            with winreg.OpenKey(root, name) as distro:
                try:
                    distro_name = winreg.QueryValueEx(distro, "DistributionName")[0]
                except FileNotFoundError:
                    continue
                if not isinstance(distro_name, str):
                    raise OSError("invalid WSL distribution name")
                normalized = distro_name.casefold()
                if distribution is not None:
                    if normalized != distribution.casefold():
                        continue
                elif normalized != "ubuntu" and not normalized.startswith("ubuntu-"):
                    continue
                base = winreg.QueryValueEx(distro, "BasePath")[0]
                version = winreg.QueryValueEx(distro, "Version")[0]
                if not isinstance(base, str) or not base or version != 2:
                    raise OSError("Ubuntu registration is not a valid WSL2 distribution")
                if base.startswith("\\\\?\\"):
                    base = base[4:]
                candidates.append((distro_name, Path(base) / "ext4.vhdx"))
    if len(candidates) != 1:
        raise OSError("expected exactly one registered Ubuntu WSL2 distribution; found %d" % len(candidates))
    return candidates[0]


def query_guest(name):
    """Query the guest root filesystem; this may start the distribution."""
    command = ["wsl.exe", "--distribution", name, "--exec", "python3", "-c",
               "import json,os,pathlib; s=os.statvfs('/'); d=os.stat('/').st_dev; "
               "p=pathlib.Path('/sys/dev/block/%d:%d/size' % (os.major(d),os.minor(d))); "
               "print(json.dumps({'used':(s.f_blocks-s.f_bfree)*s.f_frsize,"
               "'available':s.f_bavail*s.f_frsize,'filesystem_total':s.f_blocks*s.f_frsize,"
               "'root_device':int(p.read_text())*512 if p.is_file() else None}))"]
    result = subprocess.run(command, capture_output=True, timeout=10, check=True)
    output = result.stdout
    if not output or len(output) > 512:
        raise ValueError("invalid guest filesystem response")
    try:
        metrics = json.loads(output)
    except (ValueError, UnicodeError) as exc:
        raise ValueError("invalid guest filesystem response") from exc
    if (not isinstance(metrics, dict) or set(metrics) != {"used", "available", "filesystem_total", "root_device"}
            or any(type(metrics[key]) is not int or metrics[key] < 0
                   for key in ("used", "available", "filesystem_total"))
            or (metrics["root_device"] is not None and
                (type(metrics["root_device"]) is not int or metrics["root_device"] <= 0))
            or metrics["used"] > metrics["filesystem_total"]
            or metrics["available"] > metrics["filesystem_total"]):
        raise ValueError("invalid guest filesystem response")
    return metrics


def collect_report(include_guest=False, distribution=None):
    report = {"host": {"status": "unavailable"}, "guest": {
        "status": "unavailable",
        "reason": "Guest metrics require a WSL invocation, which could start the distribution.",
        "used_thresholds_bytes": {"warning": GUEST_WARNING, "critical": GUEST_CRITICAL, "stop": GUEST_STOP},
    }}
    try:
        name, vhd = discover_ubuntu_vhd(distribution) if distribution is not None else discover_ubuntu_vhd()
        stat = vhd.stat()
        if not vhd.is_file():
            raise OSError("registered VHD is not a regular file")
        free = shutil.disk_usage(vhd).free
        try:
            allocated = allocated_file_bytes(vhd)
            allocation_error = None
        except OSError as exc:
            allocated, allocation_error = None, str(exc)
        try:
            capacity = virtual_disk_capacity(vhd)
            capacity_error = None
        except OSError as exc:
            capacity, capacity_error = None, str(exc)
        report["host"] = {
            "status": host_level(free), "distribution": name, "vhd_path": str(vhd),
            "volume_free_bytes": free, "vhd_file_bytes": stat.st_size,
            "vhd_allocated_bytes": allocated, "allocation_error": allocation_error,
            "vhd_virtual_capacity_bytes": capacity, "capacity_error": capacity_error,
            "free_thresholds_bytes": {"warning": HOST_WARNING, "stop": HOST_STOP},
        }
    except (OSError, ValueError) as exc:
        report["host"]["reason"] = str(exc)
    if include_guest and report["host"]["status"] != "unavailable":
        try:
            metrics = query_guest(report["host"]["distribution"])
            used = metrics["used"]
            report["guest"] = {
                "status": guest_level(used), "used_bytes": used,
                "available_bytes": metrics["available"], "filesystem_total_bytes": metrics["filesystem_total"],
                "root_device_bytes": metrics["root_device"],
                "used_thresholds_bytes": {"warning": GUEST_WARNING, "critical": GUEST_CRITICAL, "stop": GUEST_STOP},
            }
        except (OSError, ValueError, subprocess.SubprocessError) as exc:
            report["guest"]["reason"] = "Guest query failed: " + str(exc)
    # A stop remains decisive; otherwise any missing metric prevents a pass.
    statuses = (report["host"]["status"], report["guest"]["status"])
    report["status"] = next(level for level in ("stop", "unavailable", "critical", "warning", "ok") if level in statuses)
    return report


def main():
    parser = argparse.ArgumentParser(description="Report WSL backing-volume and optional guest-root storage.")
    parser.add_argument("--guest", action="store_true", help="Query guest root usage; may start Ubuntu")
    parser.add_argument("--distribution", help="Select an exact registered WSL distribution")
    parser.add_argument("--host-only", action="store_true", help="Return the host result without querying WSL")
    args = parser.parse_args()
    report = collect_report(include_guest=args.guest, distribution=args.distribution)
    if args.host_only:
        report = report["host"]
        print(json.dumps(report, indent=2))
        return 2 if report["status"] in ("unavailable", "stop") else 0
    print(json.dumps(report, indent=2))
    return 2 if report["status"] in ("unavailable", "critical", "stop") else 0


if __name__ == "__main__":
    sys.exit(main())
