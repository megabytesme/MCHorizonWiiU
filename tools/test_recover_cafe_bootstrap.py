import hashlib
import io
import json
from pathlib import Path
import tempfile
import unittest
from unittest import mock
from urllib.request import Request

from tools import recover_cafe_bootstrap as recovery


class Response:
    def __init__(self, data, url):
        self.data = io.BytesIO(data)
        self.url = url

    def __enter__(self):
        return self

    def __exit__(self, *_args):
        self.data.close()

    def geturl(self):
        return self.url

    def read(self, size=-1):
        return self.data.read(size)


class RecoverCafeBootstrapTests(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.root = Path(self.temporary.name)
        self.output = self.root / "output"
        self.temp_root = self.root / "system-temp"
        self.temp_root.mkdir()
        self.payloads = [f"pinned content {index}".encode() for index in range(5)]
        self.records = [
            {"name": f"input-{index}.tar.xz",
             "url": f"https://static.rust-lang.org/dist/input-{index}.tar.xz",
             "sha256": hashlib.sha256(payload).hexdigest()}
            for index, payload in enumerate(self.payloads)
        ]
        self.records[-1]["url"] = (
            "https://github.com/Exzap/CafeGLSL/releases/download/v1.0.0-rc1/input-4.tar.xz"
        )
        self.lock = self.root / "lock.json"
        self.lock.write_text("{}", encoding="utf-8")
        self.build_script = self.root / "build.sh"
        self.build_script.write_text("test fixture", encoding="utf-8")
        self.records_patch = mock.patch.object(recovery, "_input_records", return_value=self.records)
        self.records_patch.start()
        self.addCleanup(self.records_patch.stop)
        self.responses = iter(self.payloads)

        def opener(url, timeout):
            self.assertEqual(timeout, 60)
            payload = next(self.responses)
            return Response(payload, url)

        self.opener = opener

    def tearDown(self):
        self.temporary.cleanup()

    def run_recovery(self, opener=None):
        return recovery.recover(
            self.output, opener=opener or self.opener, lock_path=self.lock,
            build_script_path=self.build_script, temp_root=self.temp_root,
        )

    def test_downloads_five_and_reuses_them_on_second_run(self):
        receipt = self.run_recovery()
        self.assertEqual(len(receipt["artifacts"]), 5)
        self.assertTrue((self.output / recovery.RECEIPT_NAME).is_file())
        self.assertEqual(list(self.temp_root.iterdir()), [])
        second_opener = mock.Mock(side_effect=AssertionError("unexpected network access"))
        second = self.run_recovery(second_opener)
        self.assertEqual(second, receipt)
        second_opener.assert_not_called()

    def test_existing_mismatched_archive_is_never_overwritten(self):
        self.output.mkdir()
        destination = self.output / self.records[0]["name"]
        destination.write_bytes(b"user data")
        opener = mock.Mock(side_effect=AssertionError("network should not start"))
        with self.assertRaisesRegex(ValueError, "refusing overwrite"):
            self.run_recovery(opener)
        self.assertEqual(destination.read_bytes(), b"user data")
        opener.assert_not_called()

    def test_checksum_failure_publishes_nothing_for_that_archive(self):
        def bad_opener(url, timeout):
            return Response(b"wrong", url)

        with self.assertRaisesRegex(ValueError, "failed SHA-256"):
            self.run_recovery(bad_opener)
        self.assertEqual(list(self.output.iterdir()), [])
        self.assertEqual(list(self.temp_root.iterdir()), [])

    def test_non_https_or_untrusted_redirect_is_rejected(self):
        def redirected_opener(url, timeout):
            return Response(self.payloads[0], "http://static.rust-lang.org/file")

        with self.assertRaisesRegex(ValueError, "redirected outside official HTTPS"):
            self.run_recovery(redirected_opener)
        self.assertEqual(list(self.output.iterdir()), [])

    def test_redirect_handler_rejects_untrusted_destination_before_following(self):
        handler = recovery._OfficialRedirectHandler()
        request = Request("https://static.rust-lang.org/dist/archive.tar.xz")
        with self.assertRaisesRegex(ValueError, "refusing redirect"):
            handler.redirect_request(
                request, None, 302, "Found", {}, "https://attacker.invalid/archive.tar.xz"
            )
        allowed = handler.redirect_request(
            request, None, 302, "Found", {},
            "https://objects.githubusercontent.com/release/archive.tar.xz",
        )
        self.assertEqual(allowed.full_url,
                         "https://objects.githubusercontent.com/release/archive.tar.xz")

    def test_explicit_symlink_output_is_rejected_before_following(self):
        target = self.root / "real-output"
        target.mkdir()
        symlink = self.root / "output-link"
        try:
            symlink.symlink_to(target, target_is_directory=True)
        except (OSError, NotImplementedError) as error:
            self.skipTest(f"directory symlinks are unavailable: {error}")
        opener = mock.Mock(side_effect=AssertionError("network should not start"))
        with self.assertRaisesRegex(ValueError, "output must not be a symlink"):
            recovery.recover(
                symlink, opener=opener, lock_path=self.lock,
                build_script_path=self.build_script, temp_root=self.temp_root,
            )
        opener.assert_not_called()
        self.assertEqual(list(target.iterdir()), [])

    def test_canonical_lock_yields_only_the_four_rust_archives(self):
        self.records_patch.stop()
        lock = recovery.LOCK.read_bytes()
        script = recovery.BUILD_SCRIPT.read_bytes()
        records = recovery._input_records(lock, script)
        self.assertEqual(len(records), 5)
        self.assertEqual(
            {record["name"] for record in records},
            {
                "cargo-beta-x86_64-unknown-linux-gnu.tar.xz",
                "rust-std-beta-x86_64-unknown-linux-gnu.tar.xz",
                "rustc-beta-x86_64-unknown-linux-gnu.tar.xz",
                "rust-dev-nightly-x86_64-unknown-linux-gnu.tar.xz",
                "cafeglsl-1.0.0-rc1-linux-x86_64.tar.xz",
            },
        )
        self.assertTrue(all(record["url"].startswith("https://") for record in records))


if __name__ == "__main__":
    unittest.main()
