#!/usr/bin/env python3
"""Compare named HZP/ZIP files in two preserved capture directories."""

import argparse
import hashlib
import json
from pathlib import Path
import stat


EXTENSIONS = {".hzp", ".zip"}
DISCLAIMER = (
    "Byte identity shows that files match; it does not prove their origin. "
    "Differences show that files changed; they do not prove who made the change."
)


def _inventory(directory):
    directory = Path(directory)
    if directory.is_symlink() or not directory.is_dir():
        raise ValueError(f"not a real directory: {directory}")

    found = {}
    for path in directory.iterdir():
        if path.suffix.lower() not in EXTENSIONS:
            continue
        info = path.lstat()
        if stat.S_ISLNK(info.st_mode):
            raise ValueError(f"symlink capture file is not allowed: {path.name}")
        if not stat.S_ISREG(info.st_mode):
            continue
        digest = hashlib.sha256()
        with path.open("rb") as stream:
            for block in iter(lambda: stream.read(1024 * 1024), b""):
                digest.update(block)
        found[path.name] = {"bytes": info.st_size, "sha256": digest.hexdigest()}
    return found


def compare_directories(left, right):
    """Return a stable JSON-compatible inventory comparison for two directories."""
    before, after = _inventory(left), _inventory(right)
    files = []
    for name in sorted(before.keys() | after.keys(), key=lambda value: (value.casefold(), value)):
        old, new = before.get(name), after.get(name)
        if old is None:
            status = "new"
        elif new is None:
            status = "missing"
        elif old["sha256"] == new["sha256"]:
            status = "identical"
        else:
            status = "changed"
        files.append({"name": name, "status": status, "left": old, "right": new})
    return {"left_directory": str(Path(left)), "right_directory": str(Path(right)),
            "files": files, "interpretation": DISCLAIMER}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("left", type=Path, help="first preserved directory")
    parser.add_argument("right", type=Path, help="second preserved directory")
    args = parser.parse_args()
    try:
        result = compare_directories(args.left, args.right)
    except (OSError, ValueError) as error:
        parser.error(str(error))
    print(json.dumps(result, indent=2, sort_keys=True) + "\n", end="")


if __name__ == "__main__":
    main()
