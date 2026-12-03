import importlib.util
import io
import os
from pathlib import Path
import shutil
import subprocess
import signal
import tempfile
import time
import sys
import unittest
from unittest import mock
import uuid

import build_supervision

PATH = Path(__file__).resolve().parents[2] / "tools" / "wiiu_build_supervisor.py"
spec = importlib.util.spec_from_file_location("wiiu_build_supervisor", PATH)
supervisor = importlib.util.module_from_spec(spec)
spec.loader.exec_module(supervisor)


class IdentityTests(unittest.TestCase):
    def test_requires_exact_transient_invocation_and_main_pid(self):
        invocation = "a" * 32
        good = f"Id=test.service\nInvocationID={invocation}\nTransient=yes\nMainPID={os.getpid()}\n"
        with mock.patch.dict(os.environ, {"INVOCATION_ID": invocation}), mock.patch.object(supervisor.subprocess, "run") as run:
            run.return_value = subprocess.CompletedProcess([], 0, good, "")
            self.assertTrue(supervisor.identity("test.service"))
            for bad in (good.replace("test.service", "other.service"), good.replace(invocation, "b" * 32), good.replace("Transient=yes", "Transient=no"), good.replace(f"MainPID={os.getpid()}", "MainPID=1")):
                run.return_value = subprocess.CompletedProcess([], 0, bad, "")
                self.assertFalse(supervisor.identity("test.service"))
            run.return_value = subprocess.CompletedProcess([], 1, good, "")
            self.assertFalse(supervisor.identity("test.service"))

    def test_missing_invocation_does_not_query(self):
        with mock.patch.dict(os.environ, {}, clear=True), mock.patch.object(supervisor.subprocess, "run") as run:
            self.assertFalse(supervisor.identity("test.service"))
            run.assert_not_called()


class ServiceTests(unittest.TestCase):
    def test_identity_failure_never_launches_build(self):
        with mock.patch.object(supervisor, "identity", return_value=False), mock.patch.object(supervisor.subprocess, "Popen") as start:
            self.assertEqual(supervisor.service("test.service", 1, ["build"]), 1)
            start.assert_not_called()

    def test_initial_storage_failure_never_launches_build(self):
        stdin = mock.Mock(buffer=io.BytesIO(b'{"environment":{},"anchors":[]}\n'))
        with mock.patch.object(supervisor, "identity", return_value=True), mock.patch.object(supervisor, "require_wsl_storage", side_effect=ValueError("query failed")), mock.patch.object(supervisor.subprocess, "Popen") as start, mock.patch.object(sys, "stdin", stdin):
            self.assertEqual(supervisor.service("test.service", 1, ["build"]), 1)
            start.assert_not_called()

    @unittest.skipUnless(sys.platform == "linux", "Linux supervisor socket required")
    def test_periodic_failure_returns_failure(self):
        stdin = mock.Mock(buffer=io.BytesIO(b'{"environment":{},"anchors":[]}\n'))
        child = mock.Mock()
        child.poll.return_value = None
        with mock.patch.object(supervisor, "identity", return_value=True), mock.patch.object(supervisor, "require_wsl_storage", side_effect=[None, ValueError("critical")]), mock.patch.object(supervisor.subprocess, "Popen", return_value=child), mock.patch.object(sys, "stdin", stdin), mock.patch.object(supervisor.threading.Thread, "start"):
            self.assertEqual(supervisor.service("test.service", 0.001, ["build"]), 1)


@unittest.skipUnless(sys.platform.startswith("linux"), "Linux mount identities required")
class PathAnchorTests(unittest.TestCase):
    def test_new_path_and_then_disappearance(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "new"
            anchor = supervisor.capture_anchor(path, 0)
            self.assertEqual(anchor["anchor"], folder)
            path.mkdir()
            supervisor.check_anchor(anchor)
            path.rmdir()
            with self.assertRaisesRegex(ValueError, "disappeared"):
                supervisor.check_anchor(anchor)

    def test_anchor_disappearance_and_mount_change_fail_closed(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder) / "anchor"
            root.mkdir()
            anchor = supervisor.capture_anchor(root / "new", 0)
            with mock.patch.object(supervisor, "mount_id", return_value="different"):
                with self.assertRaisesRegex(ValueError, "mount changed"):
                    supervisor.check_anchor(anchor)
            root.rmdir()
            with self.assertRaisesRegex(ValueError, "cannot check"):
                supervisor.check_anchor(anchor)

    def test_low_space_and_query_failure(self):
        with tempfile.TemporaryDirectory() as folder:
            anchor = supervisor.capture_anchor(folder, 100)
            with mock.patch.object(supervisor.os, "statvfs", return_value=mock.Mock(f_frsize=1, f_bavail=99, f_bfree=99, f_blocks=100)):
                with self.assertRaisesRegex(ValueError, "emergency reserve"):
                    supervisor.check_anchor(anchor)
            with mock.patch.object(supervisor.os, "statvfs", side_effect=OSError("failed")):
                with self.assertRaisesRegex(ValueError, "cannot check"):
                    supervisor.check_anchor(anchor)

    def test_inconsistent_filesystem_statistics_fail_closed(self):
        with tempfile.TemporaryDirectory() as folder:
            anchor = supervisor.capture_anchor(folder, 0)
            for free, available in ((-1, 0), (101, 50), (50, 51), (50, -1)):
                stats = mock.Mock(f_frsize=1, f_blocks=100, f_bfree=free, f_bavail=available)
                with self.subTest(free=free, available=available), mock.patch.object(supervisor.os, "statvfs", return_value=stats):
                    with self.assertRaisesRegex(ValueError, "invalid filesystem statistics"):
                        supervisor.check_anchor(anchor)

    def test_symlink_retarget_is_rejected(self):
        with tempfile.TemporaryDirectory() as folder:
            base = Path(folder)
            (base / "a").mkdir()
            (base / "b").mkdir()
            link = base / "link"
            link.symlink_to(base / "a")
            anchor = supervisor.capture_anchor(link / "output", 0)
            link.unlink()
            link.symlink_to(base / "b")
            with self.assertRaisesRegex(ValueError, "path changed"):
                supervisor.check_anchor(anchor)


@unittest.skipUnless(sys.platform.startswith("linux") and os.environ.get("HORIZON_TEST_SYSTEMD") == "1",
                     "set HORIZON_TEST_SYSTEMD=1 inside WSL with a user systemd manager")
class SystemdIntegrationTests(unittest.TestCase):
    def setUp(self):
        self.scratch = tempfile.TemporaryDirectory(prefix="horizon-supervisor-test-")
        self.addCleanup(self.scratch.cleanup)
        self.directory = Path(self.scratch.name)
        self.fail = self.directory / "fail"
        stub = self.directory / "python.exe"
        stub.write_text("#!/bin/sh\nif [ -f \"$CHECK_FAIL\" ]; then exit 1; fi\nprintf '{\"distribution\":\"%s\",\"status\":\"ok\",\"volume_free_bytes\":107374182400}\\n' \"$WSL_DISTRO_NAME\"\n")
        stub.chmod(0o700)
        self.env = os.environ.copy()
        self.env.update(PATH=str(self.directory) + os.pathsep + self.env["PATH"],
                        CHECK_FAIL=str(self.fail), WSL_DISTRO_NAME="supervisor-test")

    def launch(self, code, *args, check_paths=()):
        checks = [part for path, minimum in check_paths for part in ("--check-path", str(path), str(minimum))]
        return subprocess.Popen([sys.executable, str(PATH), "--interval", "0.2", *checks, "--",
                                 sys.executable, "-c", code, *map(str, args)],
                                env=self.env, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)

    def child_build(self, check_paths=()):
        marker = self.directory / "pid"
        code = ('import subprocess,time,sys; p=subprocess.Popen(["sleep","60"]); '
                'open(sys.argv[1],"w").write(str(p.pid)); time.sleep(60)')
        process = self.launch(code, marker, check_paths=check_paths)
        self.addCleanup(lambda: process.poll() is None and process.kill())
        for _ in range(100):
            if marker.exists() and marker.read_text():
                return process, int(marker.read_text())
            if process.poll() is not None:
                self.fail_test_process(process)
            time.sleep(0.1)
        self.fail("build did not start")

    def fail_test_process(self, process):
        out, err = process.communicate(timeout=5)
        self.fail(f"build exited early: {process.returncode}, {out}, {err}")

    def assert_descendant_gone(self, pid):
        for _ in range(100):
            try:
                state = Path(f"/proc/{pid}/stat").read_text().split()[2]
            except FileNotFoundError:
                return
            if state == "Z":
                return
            time.sleep(0.1)
        self.fail(f"descendant {pid} still running")

    def test_nonzero_exit_status_and_output(self):
        # Older systemd-run versions normalize every nonzero service result to 1.
        # Exercise the real manager through a shim that applies that behavior.
        systemd = subprocess.run(["which", "systemd-run"], capture_output=True, text=True, check=True).stdout.strip()
        shim = self.directory / "systemd-run"
        shim.write_text(f'#!/bin/sh\n"{systemd}" "$@"\nresult=$?\n[ "$result" -eq 0 ] && exit 0\nexit 1\n')
        shim.chmod(0o700)
        process = self.launch('import sys; print("build output"); sys.exit(37)')
        out, err = process.communicate(timeout=20)
        self.assertEqual(process.returncode, 37, err)
        self.assertIn("build output", out)

    def test_storage_failure_stops_descendant(self):
        process, pid = self.child_build()
        self.fail.touch()
        _, err = process.communicate(timeout=20)
        self.assertEqual(process.returncode, 1, err)
        self.assertIn("storage check failed", err)
        self.assert_descendant_gone(pid)

    def test_insufficient_initial_path_space_never_starts_command(self):
        marker = self.directory / "should-not-exist"
        process = self.launch('import pathlib,sys; pathlib.Path(sys.argv[1]).touch()', marker,
                              check_paths=[(self.directory, 10**30)])
        _, err = process.communicate(timeout=20)
        self.assertEqual(process.returncode, 1, err)
        self.assertIn("emergency reserve", err)
        self.assertFalse(marker.exists())

    def test_missing_output_anchor_stops_descendant(self):
        output = self.directory / "output"
        output.mkdir()
        process, pid = self.child_build([(output / "new", 0)])
        output.rmdir()
        _, err = process.communicate(timeout=20)
        self.assertEqual(process.returncode, 1, err)
        self.assertIn("storage check failed", err)
        self.assert_descendant_gone(pid)

    def test_caller_interrupt_stops_descendant(self):
        process, pid = self.child_build()
        process.send_signal(signal.SIGINT)
        _, err = process.communicate(timeout=20)
        self.assertEqual(process.returncode, 130, err)
        self.assert_descendant_gone(pid)

    def test_caller_death_eof_stops_descendant(self):
        process, pid = self.child_build()
        process.kill()
        process.wait(timeout=5)
        self.assert_descendant_gone(pid)
        process.communicate(timeout=20)

    def storage_paths(self, output):
        return [(path, build_supervision.RESERVE) for path in [output, *build_supervision.common_paths()]]

    def test_direct_wsl_entrypoints_block_before_writing_when_host_check_fails(self):
        self.fail.touch()
        destination = self.directory / "output"
        cache = self.directory / "cache"
        build = PATH.parent.parent / "wiiu/builder"
        script = PATH.parent / "build_cafe_game_isolated.sh"
        sources = ["--source", str(self.directory), "--output", str(destination)]
        self.env.update(INVOCATION_ID="a" * 32, HORIZON_BUILD_SUPERVISED="1")
        for command in (
            [sys.executable, "-B", str(build / "build.py"), "assemble", *sources],
            [sys.executable, "-B", str(build / "workflow.py"), "--allow-unsigned",
             "--cache", str(cache), "build", "--output", str(destination)],
            ["bash", str(script), "--hosted-nightly", str(destination), "--source", str(self.directory),
             "--inputs", str(self.directory)],
        ):
            with self.subTest(command=command):
                result = subprocess.run(command, env=self.env, capture_output=True, text=True, timeout=20)
                self.assertEqual(result.returncode, 1, result.stderr)
                self.assertIn("Windows host storage query failed", result.stderr)
                self.assertFalse(cache.exists())
                self.assertFalse(destination.exists())

    def test_named_unit_without_a_live_supervisor_cannot_bypass_preflight(self):
        directory = PATH.parent.parent / "wiiu/builder"
        unit = "horizon-wiiu-build-" + uuid.uuid4().hex + ".service"
        result = subprocess.run(["systemd-run", "--user", "--quiet", "--wait", "--pipe",
                                 f"--unit={unit}", "--setenv=WSL_DISTRO_NAME=supervisor-test",
                                 sys.executable, "-B", str(directory / "build.py"),
                                 "assemble", "--source", str(self.directory),
                                 "--output", str(self.directory / "output")],
                                env=self.env, capture_output=True, text=True, timeout=20)
        self.assertNotEqual(result.returncode, 0, result.stderr)
        self.assertIn("cannot verify build storage supervision", result.stderr)
        self.assertFalse((self.directory / "output").exists())

    def test_nested_build_can_only_use_a_covered_destination(self):
        mount_directory = self.directory / "mount"
        actual_output = self.directory / "output"
        mount_directory.mkdir()
        actual_output.mkdir()
        recipe = self.directory / "missing-recipe.json"
        build = PATH.parent.parent / "wiiu/builder/build.py"
        command = [sys.executable, "-B", str(build), "--manifest", str(recipe),
                   "assemble", "--source", str(self.directory), "--output", str(mount_directory)]
        code = "import os,sys; os.execv(sys.argv[1], sys.argv[1:])"
        process = self.launch(code, *command, check_paths=self.storage_paths(actual_output))
        _, err = process.communicate(timeout=20)
        self.assertEqual(process.returncode, 1, err)
        self.assertIn("outside the current build supervisor's coverage", err)
        self.assertNotIn(recipe.name, err)

        paths = [(mount_directory, 0), *self.storage_paths(actual_output)]
        process = self.launch(code, *command, check_paths=paths)
        _, err = process.communicate(timeout=20)
        self.assertEqual(process.returncode, 1, err)
        self.assertIn("outside the current build supervisor's coverage", err)

        unshare = shutil.which("unshare")
        if not unshare or subprocess.run([unshare, "--user", "--map-root-user", "--mount", "true"],
                                        capture_output=True, check=False).returncode:
            self.skipTest("unprivileged mount namespaces are unavailable")
        # The production fixed-path wrapper sees the same destination through a bind mount.
        process = self.launch(code, unshare, "--user", "--map-root-user", "--mount", "sh", "-c",
                              'set -e; mount --bind "$1" "$2"; shift 2; exec "$@"',
                              "--", actual_output, mount_directory, *command,
                              check_paths=self.storage_paths(actual_output))
        _, err = process.communicate(timeout=20)
        self.assertEqual(process.returncode, 1, err)
        self.assertIn(recipe.name, err)
        self.assertNotIn("storage supervision", err)


if __name__ == "__main__":
    unittest.main()
