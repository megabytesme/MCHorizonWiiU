#!/usr/bin/env python3
"""Recover the five SHA-256-pinned Rust bootstrap and CafeGLSL archives.

This fetches build inputs only. It does not restore the private Cafe compiler,
target specification, bootstrap configuration, or target libraries.
"""

import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import tempfile
from urllib.parse import urlparse
from urllib.request import HTTPRedirectHandler, build_opener


ROOT = Path(__file__).resolve().parents[1]
LOCK = ROOT / "catalog/toolchain-cafe-v1.1.0.json"
BUILD_SCRIPT = ROOT / "wiiu/bootstrap/build.sh"
RECEIPT_NAME = "recovery-receipt.json"
CAFEGLSL_SHA256 = "fdbd561539080f1db74ec3f248edee4e1988d329a4d20f2273c72adf55015f97"
MAX_DOWNLOAD_BYTES = 2 * 1024**3
OFFICIAL_HOSTS = frozenset({
    "static.rust-lang.org",
    "ci-artifacts.rust-lang.org",
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
})


def _digest(path):
    result = hashlib.sha256()
    with path.open("rb") as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            result.update(block)
    return result.hexdigest()


def _input_records(lock_bytes, build_script):
    lock = json.loads(lock_bytes)
    if lock.get("version") != "1.1.0":
        raise ValueError("expected Cafe toolchain lock version 1.1.0")
    archives = lock.get("rust_build", {}).get("bootstrap_archives_sha256")
    if not isinstance(archives, dict) or len(archives) != 4:
        raise ValueError("lock must identify exactly four Rust bootstrap archives")

    records = []
    for relative, expected in sorted(archives.items()):
        path = Path(relative)
        if path.is_absolute() or ".." in path.parts or len(path.parts) < 2:
            raise ValueError(f"invalid archive path in lock: {relative}")
        if not isinstance(expected, str) or len(expected) != 64:
            raise ValueError(f"invalid SHA-256 in lock: {relative}")
        if path.parts[0] == "2026-09-29":
            url = f"https://static.rust-lang.org/dist/{relative}"
        elif path.parts[0].startswith("llvm-"):
            name = path.name
            commit = path.parts[0].split("-")[-2]
            url = f"https://ci-artifacts.rust-lang.org/rustc-builds/{commit}/{name}"
        else:
            raise ValueError(f"unsupported bootstrap archive location: {relative}")
        records.append({"name": path.name, "url": url, "sha256": expected})

    script = build_script.decode("utf-8")
    version = "1.0.0-rc1"
    cafe_name = f"cafeglsl-{version}-linux-x86_64.tar.xz"
    cafe_url = ("https://github.com/Exzap/CafeGLSL/releases/download/"
                f"v{version}/{cafe_name}")
    if (f'CAFEGLSL_VERSION="{version}"' not in script
            or 'https://github.com/Exzap/CafeGLSL/releases/download/v${CAFEGLSL_VERSION}/'
               'cafeglsl-${CAFEGLSL_VERSION}-linux-x86_64.tar.xz' not in script
            or CAFEGLSL_SHA256 not in script):
        raise ValueError("CafeGLSL URL or SHA-256 no longer matches bootstrap/build.sh")
    records.append({"name": cafe_name, "url": cafe_url, "sha256": CAFEGLSL_SHA256})
    if len(records) != 5 or len({item["name"] for item in records}) != 5:
        raise ValueError("expected five uniquely named pinned inputs")
    for item in records:
        parsed = urlparse(item["url"])
        if (parsed.scheme != "https" or parsed.username or parsed.password
                or parsed.hostname not in OFFICIAL_HOSTS):
            raise ValueError(f"input URL is not an allowed official HTTPS URL: {item['url']}")
    return records


def _publish_without_overwrite(staged, destination):
    """Atomically create destination, failing if another writer created it."""
    try:
        os.link(staged, destination)
    except FileExistsError:
        raise
    except OSError as error:
        raise OSError(f"cannot atomically publish {destination}: {error}") from error


class _OfficialRedirectHandler(HTTPRedirectHandler):
    """Reject a redirect before urllib sends a request to its destination."""

    def redirect_request(self, req, fp, code, msg, headers, newurl):
        target = urlparse(newurl)
        if (target.scheme != "https" or target.hostname not in OFFICIAL_HOSTS
                or target.username or target.password):
            raise ValueError(f"refusing redirect outside official HTTPS hosts: {newurl}")
        return super().redirect_request(req, fp, code, msg, headers, newurl)


def _download(record, temp_root, output_dir, opener=None):
    url = record["url"]
    parsed_url = urlparse(url)
    if parsed_url.scheme != "https" or parsed_url.hostname not in OFFICIAL_HOSTS:
        raise ValueError(f"input URL is not an allowed official HTTPS URL: {url}")
    temp_path = None
    try:
        if opener is None:
            response_context = build_opener(_OfficialRedirectHandler()).open(url, timeout=60)
        else:
            response_context = opener(url, timeout=60)
        with response_context as response:
            final = urlparse(response.geturl())
            if final.scheme != "https" or final.hostname not in OFFICIAL_HOSTS:
                raise ValueError(f"download redirected outside official HTTPS hosts: {record['name']}")
            with tempfile.NamedTemporaryFile(prefix="cafe-input-", dir=temp_root,
                                             delete=False) as temporary:
                temp_path = Path(temporary.name)
                total = 0
                digest = hashlib.sha256()
                while True:
                    block = response.read(1024 * 1024)
                    if not block:
                        break
                    total += len(block)
                    if total > MAX_DOWNLOAD_BYTES:
                        raise ValueError(f"download exceeds size limit: {record['name']}")
                    digest.update(block)
                    temporary.write(block)
        if digest.hexdigest() != record["sha256"]:
            raise ValueError(f"downloaded {record['name']} failed SHA-256 validation")
        # Download staging belongs in system temp. This second same-directory
        # staging file allows atomic, no-overwrite publication across volumes.
        publish_stage = output_dir / f".{record['name']}.{os.getpid()}.partial"
        try:
            with temp_path.open("rb") as source, publish_stage.open("xb") as target:
                shutil.copyfileobj(source, target)
                target.flush()
                os.fsync(target.fileno())
            if _digest(publish_stage) != record["sha256"]:
                raise ValueError(f"staged {record['name']} changed during publication")
            _publish_without_overwrite(publish_stage, output_dir / record["name"])
        finally:
            publish_stage.unlink(missing_ok=True)
    finally:
        if temp_path is not None:
            temp_path.unlink(missing_ok=True)


def recover(output, *, opener=None, lock_path=LOCK, build_script_path=BUILD_SCRIPT,
            temp_root=None):
    raw_output = Path(output).expanduser()
    if raw_output.is_symlink():
        raise ValueError("output must not be a symlink")
    output = raw_output.resolve()
    lock_bytes = Path(lock_path).read_bytes()
    build_script = Path(build_script_path).read_bytes()
    records = _input_records(lock_bytes, build_script)
    output.mkdir(parents=True, exist_ok=True)
    if output.is_symlink() or not output.is_dir():
        raise ValueError("output must be a real directory")

    receipt_path = output / RECEIPT_NAME
    if receipt_path.is_symlink():
        raise ValueError("recovery receipt must not be a symlink")
    if receipt_path.exists():
        try:
            old_receipt = json.loads(receipt_path.read_text(encoding="utf-8"))
        except (OSError, ValueError) as error:
            raise ValueError("existing recovery receipt is invalid; refusing to overwrite") from error
        if old_receipt.get("toolchain_lock_sha256") != hashlib.sha256(lock_bytes).hexdigest():
            raise ValueError("existing recovery receipt belongs to a different toolchain lock")

    for item in records:
        destination = output / item["name"]
        if destination.is_symlink():
            raise ValueError(f"refusing symlink input destination: {destination}")
        if destination.exists() and (not destination.is_file()
                                     or _digest(destination) != item["sha256"]):
            raise ValueError(f"existing input differs from its pin; refusing overwrite: {destination}")

    temp_root = Path(temp_root or tempfile.gettempdir())
    if not temp_root.is_dir():
        raise ValueError(f"system temporary directory is unavailable: {temp_root}")
    for item in records:
        destination = output / item["name"]
        if not destination.exists():
            _download(item, temp_root, output, opener)

    receipt = {
        "schema": 1,
        "toolchain_lock_sha256": hashlib.sha256(lock_bytes).hexdigest(),
        "artifacts": [
            {"name": item["name"], "url": item["url"], "sha256": item["sha256"],
             "bytes": (output / item["name"]).stat().st_size}
            for item in records
        ],
    }
    encoded = (json.dumps(receipt, indent=2, sort_keys=True) + "\n").encode("utf-8")
    if receipt_path.exists():
        if receipt_path.read_bytes() != encoded:
            raise ValueError("existing recovery receipt differs; refusing overwrite")
    else:
        with tempfile.NamedTemporaryFile(prefix="cafe-receipt-", dir=tempfile.gettempdir(),
                                         delete=False) as temporary:
            receipt_temp = Path(temporary.name)
            temporary.write(encoded)
            temporary.flush()
            os.fsync(temporary.fileno())
        try:
            # Copy to same-volume publication staging, then atomically link.
            staged_receipt = output / f".{RECEIPT_NAME}.{os.getpid()}.partial"
            try:
                with receipt_temp.open("rb") as source, staged_receipt.open("xb") as target:
                    shutil.copyfileobj(source, target)
                    target.flush()
                    os.fsync(target.fileno())
                _publish_without_overwrite(staged_receipt, receipt_path)
            finally:
                staged_receipt.unlink(missing_ok=True)
        finally:
            receipt_temp.unlink(missing_ok=True)
    return receipt


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path, help="directory for verified source archives and receipt")
    args = parser.parse_args()
    try:
        receipt = recover(args.output)
    except (OSError, ValueError, json.JSONDecodeError) as error:
        parser.exit(1, f"Could not recover pinned Cafe bootstrap inputs. {error}\n")
    print(f"Verified {len(receipt['artifacts'])} pinned archives in {args.output}")
    print(f"Receipt: {args.output / RECEIPT_NAME}")


if __name__ == "__main__":
    main()
