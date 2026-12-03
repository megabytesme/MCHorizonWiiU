import hashlib
import json
from pathlib import Path
import tempfile
import unittest

import capture_dir_compare as compare


class CaptureDirectoryCompareTests(unittest.TestCase):
    def test_reports_identical_changed_new_missing_and_ignores_other_files(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            left, right = root / "left", root / "right"
            left.mkdir()
            right.mkdir()
            (left / "same.HZP").write_bytes(b"same")
            (right / "same.HZP").write_bytes(b"same")
            (left / "changed.zip").write_bytes(b"before")
            (right / "changed.zip").write_bytes(b"after")
            (left / "gone.hzp").write_bytes(b"old")
            (right / "added.ZIP").write_bytes(b"new")
            (left / "notes.txt").write_bytes(b"ignored")
            report = compare.compare_directories(left, right)
            self.assertEqual([(f["name"], f["status"]) for f in report["files"]], [
                ("added.ZIP", "new"), ("changed.zip", "changed"),
                ("gone.hzp", "missing"), ("same.HZP", "identical"),
            ])
            changed = report["files"][1]
            self.assertEqual(changed["left"]["sha256"], hashlib.sha256(b"before").hexdigest())
            self.assertEqual(changed["right"]["sha256"], hashlib.sha256(b"after").hexdigest())
            self.assertIn("does not prove their origin", report["interpretation"])
            self.assertIn("do not prove who made the change", report["interpretation"])

    def test_output_is_deterministic_json(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            a, b = root / "a", root / "b"
            a.mkdir()
            b.mkdir()
            (a / "z.hzp").write_bytes(b"z")
            (a / "A.zip").write_bytes(b"a")
            first = compare.compare_directories(a, b)
            second = compare.compare_directories(a, b)
            self.assertEqual(json.dumps(first, indent=2, sort_keys=True),
                             json.dumps(second, indent=2, sort_keys=True))
            self.assertEqual([item["name"] for item in first["files"]], ["A.zip", "z.hzp"])

    def test_rejects_symlink_capture_file_without_reading_target(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            left, right = root / "left", root / "right"
            left.mkdir()
            right.mkdir()
            target = root / "target.hzp"
            target.write_bytes(b"outside")
            try:
                (left / "linked.hzp").symlink_to(target)
            except (OSError, NotImplementedError) as error:
                self.skipTest(f"file symlinks unavailable: {error}")
            with self.assertRaisesRegex(ValueError, "symlink capture file"):
                compare.compare_directories(left, right)

    def test_rejects_symlink_directory(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            target, link = root / "target", root / "link"
            target.mkdir()
            try:
                link.symlink_to(target, target_is_directory=True)
            except (OSError, NotImplementedError) as error:
                self.skipTest(f"directory symlinks unavailable: {error}")
            with self.assertRaisesRegex(ValueError, "not a real directory"):
                compare.compare_directories(link, target)


if __name__ == "__main__":
    unittest.main()
