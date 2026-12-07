import json
from pathlib import Path
import struct
import tempfile
import unittest
import zlib

import gx2_cemu_functional as func


def make_png(width, height, fill=b"\x00\x00\x00\xff"):
    raw = b"".join(b"\x00" + fill * width for _ in range(height))
    def chunk(tag, data):
        crc = zlib.crc32(tag + data) & 0xFFFFFFFF
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", crc)
    ihdr = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b"")


def make_scratch_lab(root, identity="Player"):
    app = root / "portable/sdcard/wiiu/apps/HorizonWiiU"
    (app / "launcher").mkdir(parents=True)
    (root / "input-hashes.json").write_text("{}", encoding="utf-8")
    settings = {"preferences": {"profiles": [{"identity": identity, "name": identity}]}}
    (app / "launcher/settings.0.json").write_text(json.dumps(settings), encoding="utf-8")
    return app


class DisposableLabGuardTests(unittest.TestCase):
    def test_accepts_clean_scratch_player_lab(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            make_scratch_lab(root, identity="Player")
            resolved_root, _, _ = func.verify_disposable_lab(root)
            self.assertEqual(resolved_root, root.resolve())

    def test_rejects_missing_input_hashes(self):
        with tempfile.TemporaryDirectory() as folder:
            with self.assertRaisesRegex(ValueError, "prepare a fresh disposable lab"):
                func.verify_disposable_lab(Path(folder))

    def test_rejects_active_or_stale_process_lock(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            make_scratch_lab(root)
            (root / "process.txt").write_text("1234", encoding="ascii")
            with self.assertRaisesRegex(ValueError, "process.txt"):
                func.verify_disposable_lab(root)

    def test_rejects_non_scratch_profile_identity(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            make_scratch_lab(root, identity="RealAccount")
            with self.assertRaisesRegex(ValueError, "non-scratch profile"):
                func.verify_disposable_lab(root)

    def test_rejects_populated_private_account_dir(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            app = make_scratch_lab(root)
            (app / "private").mkdir()
            (app / "private/microsoft").write_bytes(b"token")
            with self.assertRaisesRegex(ValueError, "private/ account data"):
                func.verify_disposable_lab(root)


class DisplayAndLifecycleVerifierTests(unittest.TestCase):
    def test_verifies_distinct_tv_and_gamepad_dimensions(self):
        tv = make_png(1920, 1080, b"\x10\x20\x30\xff")
        gp = make_png(854, 480, b"\x40\x50\x60\xff")
        result = func.verify_distinct_displays(tv, gp)
        self.assertEqual(result["tv_dimensions"], [1920, 1080])
        self.assertEqual(result["gamepad_dimensions"], [854, 480])

    def test_rejects_wrong_tv_or_gamepad_dimensions(self):
        tv = make_png(1280, 720)
        gp = make_png(854, 480)
        with self.assertRaisesRegex(ValueError, "TV dimensions"):
            func.verify_distinct_displays(tv, gp)

    def test_verifies_default_servers_without_duplicates_and_preserves_user_entries(self):
        entries = [
            {"name": "Horizon", "address": "play.horizon.example"},
            {"name": "Custom", "address": "192.168.1.50:25565"},
        ]
        res = func.verify_server_entries(entries, ["play.horizon.example"], ["192.168.1.50:25565"])
        self.assertEqual(res["count"], 2)
        with self.assertRaisesRegex(ValueError, "duplicate"):
            func.verify_server_entries(entries + [entries[0]], ["play.horizon.example"])

    def test_verifies_clean_exit_and_bulk_heap_recovery(self):
        serial = "\n".join([
            "Horizon pregame: procui.closed",
            func.BULK_HEAP_CHECKPOINT,
            "coreinit.exit(0)",
        ])
        res = func.verify_clean_exit_and_heap(serial)
        self.assertTrue(res["bulk_heap_recovered"])
        self.assertTrue(res["clean_exit"])

    def test_rejects_fault_marker_in_serial(self):
        serial = "\n".join([
            "Horizon pregame: procui.closed",
            "AX shutdown skipped",
            func.BULK_HEAP_CHECKPOINT,
            "coreinit.exit(0)",
        ])
        with self.assertRaisesRegex(ValueError, "fault marker"):
            func.verify_clean_exit_and_heap(serial)


if __name__ == "__main__":
    unittest.main()
