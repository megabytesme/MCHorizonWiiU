import importlib.util
import ctypes
from pathlib import Path
import tempfile
import subprocess
import types
import unittest
from unittest import mock

SPEC = importlib.util.spec_from_file_location("wiiu_storage_doctor", Path(__file__).resolve().parents[2] / "tools" / "wiiu_storage_doctor.py")
doctor = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(doctor)


class StorageDoctorTests(unittest.TestCase):
    def test_virtual_capacity_api_success_and_errors(self):
        class Function:
            def __init__(self, implementation):
                self.implementation = implementation
            def __call__(self, *args):
                return self.implementation(*args)

        state = {"open_error": 0, "info_error": 0, "closed": 0}
        def open_disk(storage, path, access, flags, params, handle):
            self.assertEqual((storage._obj.device, access, flags), (3, 0x80000, 0))
            self.assertEqual((params._obj.version, params._obj.rw_depth), (1, 0))
            handle._obj.value = 123
            return state["open_error"]
        def info(handle, size, result, used):
            self.assertEqual(handle.value, 123)
            self.assertEqual(result._obj.version, 1)
            result._obj.size.virtual = 250 * doctor.GIB
            return state["info_error"]
        def close(handle):
            state["closed"] += 1
            return 1
        disk = types.SimpleNamespace(OpenVirtualDisk=Function(open_disk), GetVirtualDiskInformation=Function(info))
        kernel = types.SimpleNamespace(CloseHandle=Function(close))
        with mock.patch.object(doctor.sys, "platform", "win32"), \
                mock.patch.object(ctypes, "WinDLL", side_effect=lambda name, **kw: disk if name == "virtdisk" else kernel, create=True), \
                mock.patch.object(ctypes, "FormatError", side_effect=lambda code: "access denied" if code == 5 else "sharing violation", create=True):
            self.assertEqual(doctor.virtual_disk_capacity("example.vhdx"), 250 * doctor.GIB)
            self.assertEqual(state["closed"], 1)
            state["open_error"] = 5
            with self.assertRaisesRegex(OSError, "Windows error 5.*access denied"):
                doctor.virtual_disk_capacity("example.vhdx")
            self.assertEqual(state["closed"], 1)
            state["open_error"], state["info_error"] = 0, 32
            with self.assertRaisesRegex(OSError, "Windows error 32.*sharing violation"):
                doctor.virtual_disk_capacity("example.vhdx")
            self.assertEqual(state["closed"], 2)

    def test_capacity_failure_is_explicit_without_losing_host_report(self):
        with tempfile.TemporaryDirectory() as tmp:
            vhd = Path(tmp) / "ext4.vhdx"
            vhd.touch()
            with mock.patch.object(doctor, "discover_ubuntu_vhd", return_value=("Ubuntu", vhd)), \
                    mock.patch.object(doctor, "virtual_disk_capacity", side_effect=OSError("access denied or locked")), \
                    mock.patch.object(doctor.shutil, "disk_usage") as usage:
                usage.return_value.free = 100 * doctor.GIB
                host = doctor.collect_report()["host"]
            self.assertEqual(host["status"], "ok")
            self.assertIsNone(host["vhd_virtual_capacity_bytes"])
            self.assertIn("access denied or locked", host["capacity_error"])

    def test_threshold_boundaries(self):
        gib = doctor.GIB
        for free, expected in [(14 * gib, "stop"), (15 * gib, "warning"), (29 * gib, "warning"), (30 * gib, "ok")]:
            self.assertEqual(doctor.host_level(free), expected)
        for used, expected in [(159 * gib, "ok"), (160 * gib, "warning"), (200 * gib, "critical"), (220 * gib, "stop")]:
            self.assertEqual(doctor.guest_level(used), expected)

    def test_reports_backing_volume_and_logical_size(self):
        with tempfile.TemporaryDirectory() as tmp:
            vhd = Path(tmp) / "ext4.vhdx"
            vhd.write_bytes(b"12345")
            with mock.patch.object(doctor, "discover_ubuntu_vhd", return_value=("Ubuntu", vhd)), mock.patch.object(doctor.shutil, "disk_usage") as usage, mock.patch.object(doctor, "allocated_file_bytes", return_value=3), mock.patch.object(doctor, "virtual_disk_capacity", return_value=250 * doctor.GIB):
                usage.return_value.free = 20 * doctor.GIB
                report = doctor.collect_report()
            self.assertEqual(report["host"]["status"], "warning")
            self.assertEqual(report["host"]["vhd_file_bytes"], 5)
            self.assertEqual(report["host"]["vhd_allocated_bytes"], 3)
            self.assertEqual(report["host"]["vhd_virtual_capacity_bytes"], 250 * doctor.GIB)
            self.assertIsNone(report["host"]["capacity_error"])
            self.assertEqual(report["guest"]["status"], "unavailable")
            self.assertEqual(report["status"], "unavailable")
            usage.assert_called_once_with(vhd)

    def test_healthy_host_does_not_pass_without_guest_metrics(self):
        with tempfile.TemporaryDirectory() as tmp:
            vhd = Path(tmp) / "ext4.vhdx"
            vhd.touch()
            with mock.patch.object(doctor, "discover_ubuntu_vhd", return_value=("Ubuntu", vhd)), mock.patch.object(doctor.shutil, "disk_usage") as usage, mock.patch("builtins.print"), mock.patch.object(doctor.sys, "argv", ["doctor"]):
                usage.return_value.free = 100 * doctor.GIB
                report = doctor.collect_report()
                self.assertEqual(report["host"]["status"], "ok")
                self.assertEqual(report["status"], "unavailable")
                self.assertEqual(doctor.main(), 2)

    def test_host_stop_is_preserved_as_overall_stop(self):
        with tempfile.TemporaryDirectory() as tmp:
            vhd = Path(tmp) / "ext4.vhdx"
            vhd.touch()
            with mock.patch.object(doctor, "discover_ubuntu_vhd", return_value=("Ubuntu", vhd)), mock.patch.object(doctor.shutil, "disk_usage") as usage:
                usage.return_value.free = 10 * doctor.GIB
                self.assertEqual(doctor.collect_report()["status"], "stop")

    def test_missing_or_ambiguous_discovery_fails_closed(self):
        for error in [OSError("missing registry"), OSError("multiple Ubuntu distributions")]:
            with self.subTest(error=error), mock.patch.object(doctor, "discover_ubuntu_vhd", side_effect=error):
                self.assertEqual(doctor.collect_report()["host"]["status"], "unavailable")
                with mock.patch("builtins.print"), mock.patch.object(doctor.sys, "argv", ["doctor"]):
                    self.assertEqual(doctor.main(), 2)

    def test_guest_opt_in_combines_levels_and_fails_closed(self):
        with tempfile.TemporaryDirectory() as tmp:
            vhd = Path(tmp) / "ext4.vhdx"
            vhd.touch()
            with mock.patch.object(doctor, "discover_ubuntu_vhd", return_value=("Ubuntu", vhd)), mock.patch.object(doctor.shutil, "disk_usage") as usage, mock.patch.object(doctor, "query_guest") as guest:
                usage.return_value.free = 100 * doctor.GIB
                for used, expected in [(100, "ok"), (160 * doctor.GIB, "warning"), (200 * doctor.GIB, "critical"), (220 * doctor.GIB, "stop")]:
                    guest.return_value = {"used": used, "available": 1, "filesystem_total": 256 * doctor.GIB, "root_device": 256 * doctor.GIB}
                    self.assertEqual(doctor.collect_report(True)["status"], expected)
                guest.side_effect = subprocess.TimeoutExpired("wsl", 10)
                self.assertEqual(doctor.collect_report(True)["status"], "unavailable")
                guest.reset_mock()
                doctor.collect_report()
                guest.assert_not_called()

    def test_guest_output_is_strict_and_query_is_bounded(self):
        with mock.patch.object(doctor.subprocess, "run") as run:
            run.return_value.stdout = b'{"used":12345,"available":100,"filesystem_total":20000,"root_device":25000}\n'
            self.assertEqual(doctor.query_guest("Ubuntu")["used"], 12345)
            self.assertEqual(run.call_args.kwargs["timeout"], 10)
            self.assertTrue(run.call_args.kwargs["check"])
            for output in [b"", b"42 extra\n", b"{}", b'{"used":-1}', b"9" * 513]:
                run.return_value.stdout = output
                with self.subTest(output=output), self.assertRaises(ValueError):
                    doctor.query_guest("Ubuntu")

    def test_registry_discovery_and_ambiguous_ubuntu(self):
        class Key:
            def __init__(self, name):
                self.name = name
            def __enter__(self):
                return self
            def __exit__(self, *args):
                pass

        entries = {"one": {"DistributionName": "Ubuntu-24.04", "BasePath": r"C:\wsl", "Version": 2},
                   "other": {"DistributionName": "Debian"}}
        def open_key(parent, name):
            return Key("root" if parent == 1 else name)
        def value(key, name):
            if name not in entries[key.name]:
                raise FileNotFoundError(name)
            return entries[key.name][name], 1
        registry = types.SimpleNamespace(HKEY_CURRENT_USER=1, OpenKey=open_key,
            QueryInfoKey=lambda key: (len(entries), 0, 0),
            EnumKey=lambda key, index: list(entries)[index], QueryValueEx=value)
        with mock.patch.dict("sys.modules", {"winreg": registry}), mock.patch.object(doctor.sys, "platform", "win32"):
            name, path = doctor.discover_ubuntu_vhd()
            self.assertEqual(name, "Ubuntu-24.04")
            self.assertEqual(path.name, "ext4.vhdx")
            entries["other"] = {"DistributionName": "Ubuntu", "BasePath": r"D:\wsl", "Version": 2}
            with self.assertRaises(OSError):
                doctor.discover_ubuntu_vhd()
            name, _ = doctor.discover_ubuntu_vhd("Ubuntu")
            self.assertEqual(name, "Ubuntu")
            with self.assertRaises(OSError):
                doctor.discover_ubuntu_vhd("missing")

    def test_missing_vhd_fails_closed(self):
        with tempfile.TemporaryDirectory() as tmp, mock.patch.object(doctor, "discover_ubuntu_vhd", return_value=("Ubuntu", Path(tmp) / "missing.vhdx")):
            self.assertEqual(doctor.collect_report()["host"]["status"], "unavailable")


if __name__ == "__main__":
    unittest.main()
