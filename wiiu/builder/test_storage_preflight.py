import json
from pathlib import Path
import subprocess
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

import storage_preflight as preflight
import workflow


class StoragePreflightTests(unittest.TestCase):
    def setUp(self):
        self.uname = patch.object(preflight.os, "uname", create=True, return_value=SimpleNamespace(release="5.15.0-microsoft-standard-WSL2"))
        self.env = patch.dict(preflight.os.environ, {"WSL_DISTRO_NAME": "Custom Ubuntu"})
        self.stat = patch.object(preflight.os, "statvfs", create=True, return_value=SimpleNamespace(f_blocks=100, f_bfree=50, f_bavail=50, f_frsize=preflight.GIB))
        self.run = patch.object(preflight.subprocess, "run", return_value=SimpleNamespace(returncode=0, stdout=json.dumps({"status": "ok", "distribution": "Custom Ubuntu", "volume_free_bytes": 100 * preflight.GIB})))
        for item in (self.uname, self.env, self.stat, self.run):
            item.mock = item.start()
            self.addCleanup(item.stop)

    def test_exact_distribution_and_bounded_host_query(self):
        preflight.require_wsl_storage()
        args, kwargs = self.run.mock.call_args
        self.assertEqual(args[0][-1], "Custom Ubuntu")
        self.assertEqual(kwargs["timeout"], 15)
        self.assertIn("discover_ubuntu_vhd", kwargs["input"])

    def test_fail_closed_on_query_errors_and_wrong_distribution(self):
        for outcome in (FileNotFoundError("python.exe"), subprocess.TimeoutExpired("python.exe", 15)):
            self.run.mock.side_effect = outcome
            with self.subTest(outcome=outcome), self.assertRaisesRegex(ValueError, "interop"):
                preflight.require_wsl_storage()
        self.run.mock.side_effect = None
        for response in ("bad json", json.dumps({"status":"ok", "distribution":"Ubuntu", "volume_free_bytes": 100 * preflight.GIB})):
            self.run.mock.return_value.stdout = response
            with self.subTest(response=response), self.assertRaises(ValueError):
                preflight.require_wsl_storage()

    def test_host_and_guest_reserves(self):
        for free, used in ((14, 50), (100, 200), (100, 220)):
            self.run.mock.return_value.stdout = json.dumps({"status":"ok", "distribution":"Custom Ubuntu", "volume_free_bytes":free * preflight.GIB})
            self.stat.mock.return_value = SimpleNamespace(f_blocks=250, f_bfree=250-used, f_bavail=250-used, f_frsize=preflight.GIB)
            with self.subTest(free=free, used=used), self.assertRaises(ValueError):
                preflight.require_wsl_storage()

    def test_guest_available_space_blocks_even_below_usage_threshold(self):
        self.stat.mock.return_value = SimpleNamespace(f_blocks=100, f_bfree=20, f_bavail=14, f_frsize=preflight.GIB)
        with self.assertRaisesRegex(ValueError, "guest root has only"):
            preflight.require_wsl_storage()

    def test_invalid_guest_statistics_fail_before_host_query(self):
        for free, available in ((-1, 0), (101, 50), (50, 51), (50, -1)):
            self.stat.mock.return_value = SimpleNamespace(f_blocks=100, f_bfree=free, f_bavail=available, f_frsize=preflight.GIB)
            with self.subTest(free=free, available=available), self.assertRaisesRegex(ValueError, "invalid guest root filesystem statistics"):
                preflight.require_wsl_storage()
        self.run.mock.assert_not_called()

    def test_native_linux_does_not_query_windows(self):
        self.uname.mock.return_value.release = "linux-standard"
        preflight.os.environ.pop("WSL_DISTRO_NAME", None)
        preflight.require_wsl_storage()
        self.run.mock.assert_not_called()

    def test_workflow_stops_before_selection_or_cache_write(self):
        with tempfile.TemporaryDirectory() as tmp, patch.object(workflow.sys, "platform", "linux"), patch.object(workflow.storage_preflight, "require_wsl_storage", side_effect=ValueError("preflight")), patch.object(workflow, "selection") as selection, patch.object(workflow, "cache_lock") as lock:
            target = Path(tmp) / "output"
            result = workflow.main(["--allow-unsigned", "--cache", str(Path(tmp) / "cache"), "build", "--output", str(target)])
            self.assertEqual(result, 1)
            selection.assert_not_called()
            lock.assert_not_called()
            self.assertFalse(target.exists())


if __name__ == "__main__":
    unittest.main()
