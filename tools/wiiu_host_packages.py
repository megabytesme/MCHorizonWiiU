"""Publish a managed package on the Windows host through WSL interop."""
from contextlib import ExitStack, contextmanager
import ctypes
from ctypes import wintypes
import hashlib
import json
import msvcrt
import os
from pathlib import Path
import re
import shutil
import stat
import sys

FILES = ("HorizonWiiU.rpx", "HorizonWiiU.wuhb", "build-record.json", "code-heap.json")
FILE_READ_DATA = 0x1
FILE_WRITE_DATA = 0x2
FILE_TRAVERSE = 0x20
FILE_READ_ATTRIBUTES = 0x80
DELETE = 0x10000
SYNCHRONIZE = 0x100000
FILE_SHARE_READ = 0x1
FILE_SHARE_DELETE = 0x4
FILE_OPEN = 0x1
FILE_CREATE = 0x2
FILE_DIRECTORY_FILE = 0x1
FILE_WRITE_THROUGH = 0x2
FILE_SYNCHRONOUS_IO_NONALERT = 0x20
FILE_NON_DIRECTORY_FILE = 0x40
FILE_OPEN_REPARSE_POINT = 0x00200000
FILE_ATTRIBUTE_DIRECTORY = 0x10
DIRECTORY_READ = FILE_READ_DATA | FILE_TRAVERSE

kernel = ctypes.WinDLL("kernel32", use_last_error=True)
ntdll = ctypes.WinDLL("ntdll")


class UnicodeString(ctypes.Structure):
    _fields_ = [("length", wintypes.USHORT), ("maximum_length", wintypes.USHORT),
                ("buffer", wintypes.LPWSTR)]


class ObjectAttributes(ctypes.Structure):
    _fields_ = [("length", wintypes.ULONG), ("root", wintypes.HANDLE),
                ("name", ctypes.POINTER(UnicodeString)), ("attributes", wintypes.ULONG),
                ("security", ctypes.c_void_p), ("security_qos", ctypes.c_void_p)]


class IoStatusBlock(ctypes.Structure):
    _fields_ = [("status_or_pointer", ctypes.c_void_p), ("information", ctypes.c_size_t)]


class FileInformation(ctypes.Structure):
    _fields_ = [("attributes", wintypes.DWORD),
                ("created", wintypes.FILETIME), ("accessed", wintypes.FILETIME), ("written", wintypes.FILETIME),
                ("volume", wintypes.DWORD), ("size_high", wintypes.DWORD), ("size_low", wintypes.DWORD),
                ("links", wintypes.DWORD), ("index_high", wintypes.DWORD), ("index_low", wintypes.DWORD)]


class FileRenameInfo(ctypes.Structure):
    _fields_ = [("flags", wintypes.DWORD), ("root", wintypes.HANDLE),
                ("name_length", wintypes.DWORD), ("name", wintypes.WCHAR * 1)]


kernel.CloseHandle.argtypes = (wintypes.HANDLE,)
kernel.CreateFileW.argtypes = (wintypes.LPCWSTR, wintypes.DWORD, wintypes.DWORD, ctypes.c_void_p,
                              wintypes.DWORD, wintypes.DWORD, wintypes.HANDLE)
kernel.CreateFileW.restype = wintypes.HANDLE
kernel.GetFileInformationByHandle.argtypes = (wintypes.HANDLE, ctypes.POINTER(FileInformation))
ntdll.NtCreateFile.argtypes = (
    ctypes.POINTER(wintypes.HANDLE), wintypes.ULONG, ctypes.POINTER(ObjectAttributes),
    ctypes.POINTER(IoStatusBlock), ctypes.c_void_p, wintypes.ULONG, wintypes.ULONG, wintypes.ULONG,
    wintypes.ULONG, ctypes.c_void_p, wintypes.ULONG,
)
ntdll.NtCreateFile.restype = ctypes.c_long
ntdll.NtSetInformationFile.argtypes = (wintypes.HANDLE, ctypes.POINTER(IoStatusBlock), ctypes.c_void_p,
                                      wintypes.ULONG, ctypes.c_int)
ntdll.NtSetInformationFile.restype = ctypes.c_long
ntdll.RtlNtStatusToDosError.argtypes = (ctypes.c_long,)
ntdll.RtlNtStatusToDosError.restype = wintypes.ULONG


def checked_handle(handle, name, *, directory):
    info = FileInformation()
    if not kernel.GetFileInformationByHandle(handle, ctypes.byref(info)):
        raise ctypes.WinError(ctypes.get_last_error())
    if (bool(info.attributes & FILE_ATTRIBUTE_DIRECTORY) != directory
            or info.attributes & stat.FILE_ATTRIBUTE_REPARSE_POINT or not directory and info.links != 1):
        raise ValueError(f"expected an ordinary Windows {'directory' if directory else 'file'}: {name}")
    return [info.volume, (info.index_high << 32) | info.index_low]


def open_child(parent, name, *, directory, access, create=False, share=FILE_SHARE_READ):
    """Open one component relative to the pinned NTFS directory handle."""
    if not name or name in (".", "..") or any(character in name for character in "\\/:"):
        raise ValueError("invalid Windows package path component")
    encoded = name.encode("utf-16-le")
    text = UnicodeString(len(encoded), len(encoded) + 2, name)
    object_attributes = ObjectAttributes(ctypes.sizeof(ObjectAttributes), parent, ctypes.pointer(text),
                                         0x40, None, None)  # OBJ_CASE_INSENSITIVE
    options = FILE_SYNCHRONOUS_IO_NONALERT | FILE_OPEN_REPARSE_POINT
    options |= FILE_DIRECTORY_FILE if directory else FILE_NON_DIRECTORY_FILE
    if create:
        options |= FILE_WRITE_THROUGH
    status = IoStatusBlock()
    result = wintypes.HANDLE()
    code = ntdll.NtCreateFile(ctypes.byref(result), access | SYNCHRONIZE | FILE_READ_ATTRIBUTES,
                              ctypes.byref(object_attributes), ctypes.byref(status), None, 0,
                              share, FILE_CREATE if create else FILE_OPEN, options, None, 0)
    if code < 0:
        raise ctypes.WinError(ntdll.RtlNtStatusToDosError(code))
    try:
        identity = checked_handle(result, name, directory=directory)
        return result.value, identity
    except BaseException:
        kernel.CloseHandle(result)
        raise


@contextmanager
def open_destination_parent(destination):
    if (not destination.is_absolute() or not re.fullmatch("[a-zA-Z]:", destination.drive)
            or not destination.name or any(
                part in (".", "..") or part.endswith((" ", ".")) or ":" in part or Path(part).is_reserved()
                for part in destination.parts[1:])):
        raise ValueError("choose an absolute destination on a local Windows drive")
    kernel.GetDriveTypeW.argtypes = (wintypes.LPCWSTR,)
    if kernel.GetDriveTypeW(destination.anchor) != 3:  # DRIVE_FIXED
        raise ValueError("the Windows destination requires a fixed local drive")
    filesystem = ctypes.create_unicode_buffer(261)
    kernel.GetVolumeInformationW.argtypes = (
        wintypes.LPCWSTR, wintypes.LPWSTR, wintypes.DWORD, wintypes.LPDWORD,
        wintypes.LPDWORD, wintypes.LPDWORD, wintypes.LPWSTR, wintypes.DWORD,
    )
    if not kernel.GetVolumeInformationW(destination.anchor, None, 0, None, None, None, filesystem, len(filesystem)):
        raise ctypes.WinError(ctypes.get_last_error())
    if filesystem.value != "NTFS":
        raise ValueError("managed Windows destinations currently require NTFS")
    # Deny sharing writes and deletes for every ancestor. Resolve each next
    # component from the handle so an ancestor cannot redirect the lookup.
    with ExitStack() as stack:
        parent = kernel.CreateFileW(destination.anchor, DIRECTORY_READ | FILE_READ_ATTRIBUTES, FILE_SHARE_READ,
                                    None, 3, 0x02000000 | FILE_OPEN_REPARSE_POINT, None)
        if parent == ctypes.c_void_p(-1).value:
            raise ctypes.WinError(ctypes.get_last_error())
        stack.callback(kernel.CloseHandle, parent)
        identity = checked_handle(parent, destination.anchor, directory=True)
        for component in destination.parent.parts[1:]:
            parent, identity = open_child(parent, component, directory=True, access=DIRECTORY_READ)
            stack.callback(kernel.CloseHandle, parent)
        yield parent, identity


def require_absent(destination):
    try:
        destination.lstat()
    except FileNotFoundError:
        return
    raise ValueError(f"artifact destination already exists: {destination}")


def artifact_file(directory, name, *, write=False):
    handle, _ = open_child(directory, name, directory=False,
                           access=FILE_WRITE_DATA if write else FILE_READ_DATA, create=write)
    try:
        fd = msvcrt.open_osfhandle(handle, os.O_BINARY | (os.O_WRONLY if write else os.O_RDONLY))
    except OSError:
        kernel.CloseHandle(handle)
        raise
    return os.fdopen(fd, "wb" if write else "rb")


def verify_files(directory, expected):
    for name, digest in expected.items():
        with artifact_file(directory, name) as data:
            if hashlib.file_digest(data, "sha256").hexdigest() != digest:
                raise ValueError(f"Windows package digest differs: {name}")


def publish_name(stage, name):
    encoded = name.encode("utf-16-le")
    buffer = ctypes.create_string_buffer(ctypes.sizeof(FileRenameInfo) + len(encoded))
    details = FileRenameInfo.from_buffer(buffer)
    details.name_length = len(encoded)
    ctypes.memmove(ctypes.addressof(buffer) + FileRenameInfo.name.offset, encoded, len(encoded))
    # FileRenameInformation with a simple name and a null RootDirectory
    # renames the open object within its current parent, without replacement.
    status = IoStatusBlock()
    result = ntdll.NtSetInformationFile(stage, ctypes.byref(status), buffer, len(buffer), 10)
    if result < 0:
        raise ctypes.WinError(ntdll.RtlNtStatusToDosError(result))


def publish(source, destination, previous_parent, job, expected):
    if (not re.fullmatch("[0-9a-f]{32}", job) or set(expected) != set(FILES)
            or any(not re.fullmatch("[0-9a-f]{64}", value) for value in expected.values())):
        raise ValueError("invalid managed package inventory")
    with open_destination_parent(destination) as (parent, identity):
        if identity != previous_parent:
            raise ValueError("Windows package parent identity changed")
        require_absent(destination)
        with ExitStack() as stack:
            stage, identity = open_child(parent, f".{job}.partial", directory=True,
                                         access=DIRECTORY_READ | DELETE, create=True)
            stack.callback(kernel.CloseHandle, stage)
            for name in FILES:
                with (source / name).open("rb") as data, artifact_file(stage, name, write=True) as output:
                    shutil.copyfileobj(data, output)
                    output.flush()
                    os.fsync(output.fileno())
            verify_files(stage, expected)
            publish_name(stage, destination.name)
            # This second handle shares the original handle's granted DELETE
            # access. The original handle still forbids new delete opens.
            published, verified = open_child(parent, destination.name, directory=True, access=DIRECTORY_READ,
                                             share=FILE_SHARE_READ | FILE_SHARE_DELETE)
            stack.callback(kernel.CloseHandle, published)
            if verified != identity:
                raise ValueError("Windows package identity changed after publication")
            verify_files(published, expected)
        return {"path": str(destination), "directory": identity, "sha256": expected}


def check_published(destination, expected_directory, expected):
    if (set(expected) != set(FILES)
            or any(not re.fullmatch("[0-9a-f]{64}", value) for value in expected.values())):
        raise ValueError("invalid managed package inventory")
    with open_destination_parent(destination) as (parent, _):
        handle, identity = open_child(parent, destination.name, directory=True, access=DIRECTORY_READ)
        try:
            if identity != expected_directory:
                raise ValueError("published Windows package directory identity changed")
            verify_files(handle, expected)
        finally:
            kernel.CloseHandle(handle)
    return {"path": str(destination), "directory": identity, "sha256": expected}


def main():
    if sys.platform != "win32":
        raise ValueError("Windows Python is required to verify host packages")
    operation, path, *arguments = sys.argv[1:]
    destination = Path(path)
    if operation == "check" and not arguments:
        with open_destination_parent(destination) as (_, identity):
            require_absent(destination)
        return {"parent": identity}
    if operation == "publish" and len(arguments) == 4:
        source, parent, job, expected = arguments
        return publish(Path(source), destination, json.loads(parent), job, json.loads(expected))
    if operation == "verify" and len(arguments) == 2:
        identity, expected = arguments
        return check_published(destination, json.loads(identity), json.loads(expected))
    raise ValueError("invalid Windows package operation")


if __name__ == "__main__":
    try:
        print(json.dumps(main()))
    except (OSError, TypeError, ValueError) as error:
        print(f"Windows package: {error}", file=sys.stderr)
        sys.exit(1)
