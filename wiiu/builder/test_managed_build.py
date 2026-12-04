import argparse
import json
import os
from pathlib import Path
import shlex
import shutil
import signal
import subprocess
import sys
import tempfile
import time
import unittest
from unittest import mock

from test_rpx import fixture

if sys.platform == "linux":
    sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "tools"))
    import wiiu_managed_build as managed
    import wiiu_build_retention as retention


def artifacts(path):
    executable, bundle = managed.native.HOSTED_PACKAGES
    (path / executable).write_bytes(fixture(1030, 1056))
    (path / bundle).write_bytes(b"fixture bundle")
    report = managed.rpx.read_code_heap(path / executable)
    (path / "code-heap.json").write_text(json.dumps(report))
    record = {"schema": 1, "kind": "wiiu-hosted-game-build", "build": "passed",
              "outputs": managed.core.artifacts(path, (executable, bundle)), "code_heap": report}
    (path / "build-record.json").write_text(json.dumps(record))


@unittest.skipUnless(sys.platform == "linux", "Linux descriptor-relative filesystem operations required")
class ManagedBuildTests(unittest.TestCase):
    def setUp(self):
        f = managed.open_directory(Path("/var/tmp"))
        try:
            if managed.build_closure.mount_type(f, with_original_root=True) != "ext4":
                self.skipTest("managed fixture needs ext4 at /var/tmp")
        finally:
            os.close(f)
        temporary = tempfile.TemporaryDirectory(prefix="horizon-managed-build-test-", dir="/var/tmp")
        self.addCleanup(temporary.cleanup)
        self.temp = Path(temporary.name)
        self.root = self.temp / "managed"
        self.destination = self.temp / "published"
        managed.provision(self.root)

    def jobs(self):
        return sorted(path for path in self.root.iterdir() if not path.name.startswith("."))

    def run_fixture(self, *, failure=0, reported_invocation="a" * 32, closure="removed", extra=None):
        def run(_interval, command, status, _anchors, *, unit, invocation_file):
            self.assertEqual(command[1], str(status.parent / "workspace"))
            with self.assertRaisesRegex(ValueError, "busy"):
                with managed.locked_root(self.root):
                    self.fail("second user acquired the root during a build")
            started = json.loads((status.parent / "started.json").read_text())
            invocation_file.write_text(json.dumps({"unit": unit, "invocation": "a" * 32, "boot": started["boot"],
                                                  "group": f"/fixture/{unit}", "group_identity": [1, 2, "3"],
                                                  "hierarchy": [1, 1, "3"]}))
            status.write_text(json.dumps({"status": failure, "unit": unit, "invocation": reported_invocation}))
            return failure

        def command(path):
            artifacts(path)
            if extra is not None:
                extra(path)
            return ["fixture", str(path)]

        with (mock.patch.object(managed.supervisor, "run_supervised", side_effect=run),
              mock.patch.object(managed.supervisor, "capture_anchor"),
              mock.patch.object(managed.build_closure, "verify_closed", return_value=closure) as verify):
            result = managed.run_build(self.root, self.destination, command)
            verify.assert_called_once()
            return result

    def retain_fixture(self, age=0, size=0, *, apply=False):
        with (mock.patch.object(managed.build_supervision, "is_wsl", return_value=False),
              mock.patch.object(managed.build_closure, "verify_closed", return_value="removed")):
            return retention.retain(self.root, retention.Policy(age, size), apply=apply)

    def test_retention_applies_age_and_size_to_completed_jobs_in_completion_order(self):
        self.run_fixture()
        old = self.jobs()[0]
        old_destination = self.destination
        self.destination = self.temp / "published newer"
        self.run_fixture()
        new, = set(self.jobs()) - {old}
        preview = self.retain_fixture(age=24, size=10**9)
        budget = next(job["allocated_file_bytes"] for job in preview["decisions"] if job["job"] == new.name)
        limited = self.retain_fixture(age=24, size=budget)
        self.assertEqual([job["job"] for job in limited["decisions"] if job["action"] == "remove"], [old.name])
        self.assertEqual(self.jobs(), sorted((old, new)))
        self.assertFalse(list(self.root.glob(".retention*")))
        applied = self.retain_fixture(age=24, size=budget, apply=True)
        self.assertEqual(self.jobs(), [new])
        self.assertEqual(json.loads(Path(applied["result_receipt"]).read_text())["outcomes"][0]["status"], "removed")
        self.assertEqual(json.loads(Path(applied["plan_receipt"]).read_text())["decisions"], limited["decisions"])
        self.assertEqual(applied["estimated_allocated_file_bytes_unlinked"], applied["eligible_allocated_file_bytes"] - budget)
        self.assertEqual(applied["guest_available_bytes_delta"],
                         applied["guest_available_bytes_after"] - applied["guest_available_bytes_before"])
        expired = self.retain_fixture(age=0, size=10**9, apply=True)
        self.assertEqual(expired["outcomes"][0]["status"], "removed")
        self.assertEqual(self.jobs(), [])
        self.assertTrue((old_destination / "build-record.json").is_file())
        self.assertTrue((self.destination / "build-record.json").is_file())

    def test_retention_counts_a_proven_internal_hardlink_once(self):
        def cargo_output(workspace):
            target = workspace / "cargo-target"
            deps = target / "deps"
            deps.mkdir(parents=True)
            library = deps / "libfixture.a"
            library.write_bytes(b"Rust fixture" * 1024)
            os.link(library, target / "libfixture.a")
            self.file_bytes = library.stat().st_blocks * 512

        self.run_fixture(extra=cargo_output)
        job, = self.jobs()
        self.assertEqual((job / "workspace/cargo-target/libfixture.a").stat().st_nlink, 2)
        result = self.retain_fixture(apply=True)
        self.assertEqual(result["outcomes"][0]["status"], "removed")
        self.assertGreaterEqual(result["estimated_allocated_file_bytes_unlinked"], self.file_bytes)
        self.assertEqual(result["estimated_allocated_file_bytes_unlinked"], result["eligible_allocated_file_bytes"])
        self.assertEqual(self.jobs(), [])

    def test_retention_preserves_uncertain_jobs_and_external_data(self):
        outside = self.temp / "sentinel"
        outside.write_bytes(b"keep")
        expected = {}

        def preserve(name, *, extra=None, alter=None):
            self.destination = self.temp / ("published " + name)
            before = set(self.jobs())
            self.run_fixture(extra=extra)
            job, = set(self.jobs()) - before
            if alter is not None:
                alter(job)
            expected[job.name] = name

        preserve("external hardlink", extra=lambda work: os.link(outside, work / "link"))
        preserve("linked or special", extra=lambda work: (work / "link").symlink_to(outside))
        preserve("linked or special entry", extra=lambda work: os.mkfifo(work / "pipe"))
        preserve("HorizonWiiU.rpx", alter=lambda job: (self.destination / "HorizonWiiU.rpx").unlink())
        preserve("incomplete", alter=lambda job: (job / "completed.json").unlink())
        preserve("unsafe ownership or permissions", extra=lambda work: (work / "readonly").mkdir(mode=0o555))
        before = set(self.jobs())
        result = self.retain_fixture(apply=True)
        self.assertEqual(set(self.jobs()), before)
        for decision in result["decisions"]:
            self.assertEqual(decision["action"], "retain")
            reason = expected[decision["job"]].replace("external hardlink", "hardlink points outside")
            self.assertIn(reason, decision["reason"])
        self.assertEqual(outside.read_bytes(), b"keep")
        self.assertEqual(outside.stat().st_nlink, 2)

    def test_retention_keeps_failed_and_busy_jobs(self):
        with self.assertRaisesRegex(ValueError, "status 4"):
            self.run_fixture(failure=4)
        failed, = self.jobs()
        with managed.locked_root(self.root):
            with self.assertRaisesRegex(ValueError, "busy"):
                self.retain_fixture(apply=True)
        decision, = self.retain_fixture(apply=True)["decisions"]
        self.assertEqual((decision["job"], decision["action"]), (failed.name, "retain"))
        self.assertTrue((failed / "retained.json").is_file())

    def test_retention_keeps_an_unexpected_current_service_state(self):
        self.run_fixture()
        with mock.patch.object(managed.build_closure, "verify_closed", side_effect=ValueError("service still active")):
            plan = retention.retain(self.root, retention.Policy(0, 0), apply=True)
        decision, = plan["decisions"]
        self.assertEqual(decision["reason"], "service still active")
        self.assertEqual(decision["action"], "retain")

    def test_interrupted_removal_leaves_quarantine_and_durable_intent(self):
        self.run_fixture()
        job, = self.jobs()
        with mock.patch.object(retention, "remove_contents", side_effect=OSError("fixture interrupted")):
            result = self.retain_fixture(apply=True)
        self.assertEqual(result["status"], "interrupted")
        self.assertEqual(result["outcomes"][0]["status"], "interrupted")
        quarantine = self.root / f".quarantine-{job.name}"
        self.assertTrue((quarantine / "workspace/HorizonWiiU.rpx").is_file())
        intent = json.loads((self.root / f".reclaim-{job.name}.intent.json").read_text())
        self.assertEqual(intent["job"], job.name)
        self.assertEqual(intent["eligibility"]["cgroup"], "removed")
        self.assertEqual(intent["eligibility"]["artifact_destination"], str(self.destination))
        quarantine.rename(job)
        decision, = self.retain_fixture(apply=True)["decisions"]
        self.assertEqual(decision["reason"], "previous removal state requires review")
        self.assertTrue((job / "workspace/HorizonWiiU.rpx").is_file())

    def test_retention_detects_a_changed_tree_between_plan_and_removal(self):
        self.run_fixture()
        job, = self.jobs()
        original = managed.write_event

        def changed(directory, name, event):
            original(directory, name, event)
            if name.endswith(".plan.json"):
                (job / "workspace/changed").write_bytes(b"keep")

        with mock.patch.object(managed, "write_event", side_effect=changed):
            result = self.retain_fixture(apply=True)
        self.assertEqual(result["outcomes"][0]["error"], "managed job changed after the retention plan was recorded")
        self.assertEqual((job / "workspace/changed").read_bytes(), b"keep")
        self.assertFalse(list(self.root.glob(".quarantine-*")))

    def test_retention_fails_closed_on_clock_rollback_and_unavailable_accounting(self):
        self.run_fixture()
        job, = self.jobs()
        with mock.patch.object(os, "fstatvfs", side_effect=OSError("fixture accounting unavailable")):
            with self.assertRaisesRegex(OSError, "accounting unavailable"):
                self.retain_fixture(apply=True)
        self.assertTrue(job.is_dir())
        with mock.patch.object(retention.time, "time_ns", return_value=1):
            with self.assertRaisesRegex(ValueError, "clock moved backwards"):
                self.retain_fixture(apply=True)
        self.assertTrue(job.is_dir())

    @unittest.skipUnless(os.environ.get("HORIZON_TEST_MOUNT_NAMESPACE") == "1",
                         "set HORIZON_TEST_MOUNT_NAMESPACE=1 with Linux user and mount namespaces")
    def test_retention_rejects_same_device_bind_and_separate_mount(self):
        self.run_fixture()
        job, = self.jobs()
        outside = self.temp / "outside"
        outside.mkdir()
        sentinel = outside / "sentinel"
        sentinel.write_bytes(b"keep")
        (job / "workspace/bind").mkdir()
        (job / "workspace/separate").mkdir()
        subprocess.run(["unshare", "--user", "--map-root-user", "--mount", sys.executable, "-B", "-c", """
import subprocess, sys
from unittest import mock
from pathlib import Path
sys.path.insert(0, sys.argv[1])
import wiiu_build_retention as retention
from wiiu_build_retention import managed
root, job, outside = map(Path, sys.argv[2:])
bind = job / "workspace/bind"
other = job / "workspace/separate"
with (mock.patch.object(managed.build_supervision, "is_wsl", return_value=False),
      mock.patch.object(managed.build_closure, "boot_id", return_value="00000000-0000-0000-0000-000000000000")):
    subprocess.run(["mount", "--bind", outside, bind], check=True)
    assert outside.stat().st_dev == bind.stat().st_dev
    plan = retention.retain(root, retention.Policy(0, 0), apply=True)
    assert plan["decisions"][0]["action"] == "retain", plan
    assert "mount boundary" in plan["decisions"][0]["reason"], plan
    subprocess.run(["umount", bind], check=True)
    subprocess.run(["mount", "-t", "tmpfs", "tmpfs", other], check=True)
    assert outside.stat().st_dev != other.stat().st_dev
    plan = retention.retain(root, retention.Policy(0, 0), apply=True)
    assert plan["decisions"][0]["action"] == "retain", plan
    assert "mount boundary" in plan["decisions"][0]["reason"], plan
    subprocess.run(["umount", other], check=True)
""", str(managed.supervisor.ROOT / "tools"), str(self.root), str(job), str(outside)], check=True, timeout=30)
        self.assertEqual(sentinel.read_bytes(), b"keep")
        self.assertTrue((job / "workspace/HorizonWiiU.rpx").is_file())

    @unittest.skipUnless(os.environ.get("HORIZON_TEST_MOUNT_NAMESPACE") == "1",
                         "set HORIZON_TEST_MOUNT_NAMESPACE=1 with Linux user and mount namespaces")
    def test_publication_and_retention_reject_an_alias_of_a_managed_descendant(self):
        self.run_fixture()
        job, = self.jobs()
        workspace = job / "workspace"
        in_workspace = self.destination.rename(workspace / "publication")
        alias = self.temp / "mount alias"
        alias.mkdir()
        (workspace / "nested").mkdir()
        subprocess.run(["unshare", "--user", "--map-root-user", "--mount", sys.executable, "-B", "-c", """
import json, os, subprocess, sys
from pathlib import Path
from unittest import mock
sys.path.insert(0, sys.argv[1])
import wiiu_build_retention as retention
from wiiu_build_retention import managed

root, job, alias = map(Path, sys.argv[2:])
subprocess.run(["mount", "--bind", job / "workspace", alias], check=True)
try:
    with managed.locked_root(root) as (root_fd, _):
        for marker in ("started.json", "completed.json"):
            data = json.loads((job / marker).read_text())
            data["artifact_destination"] = str(alias / "publication")
            if marker == "completed.json":
                data["artifact_directory"]["path"] = data["artifact_destination"]
            (job / marker).write_text(json.dumps(data))
        try:
            managed.open_destination(root, root_fd, alias / "new publication")
        except ValueError as error:
            assert "mounted filesystem subtree" in str(error), error
        else:
            raise AssertionError("publication accepted a managed workspace alias")
    with mock.patch.object(managed.build_closure, "boot_id", return_value="00000000-0000-0000-0000-000000000000"):
        plan = retention.retain(root, retention.Policy(0, 0), apply=True)
    decision, = plan["decisions"]
    assert decision["action"] == "retain", plan
    assert "mounted filesystem subtree" in decision["reason"], plan
    subprocess.run(["mount", "-t", "tmpfs", "tmpfs", alias / "nested"], check=True)
    try:
        with managed.locked_root(root) as (root_fd, _):
            nested = managed.open_directory(alias / "nested")
            try:
                managed.external_filesystem(root_fd, nested)
            except ValueError as error:
                assert "mounted filesystem subtree" in str(error), error
            else:
                raise AssertionError("a nested full mount hid a managed workspace alias")
            finally:
                os.close(nested)
    finally:
        subprocess.run(["umount", alias / "nested"], check=True)
finally:
    subprocess.run(["umount", alias], check=True)
""", str(managed.supervisor.ROOT / "tools"), str(self.root), str(job), str(alias)], check=True, timeout=30)
        self.assertTrue(job.is_dir())
        self.assertEqual((in_workspace / "HorizonWiiU.wuhb").read_bytes(), b"fixture bundle")
        self.assertFalse((workspace / "new publication").exists())

    def test_configured_retention_runs_after_a_successful_build(self):
        self.root = self.temp / "automatic retention"
        with mock.patch.object(sys, "argv", ["wiiu_managed_build.py", "provision", str(self.root),
                                            "--max-age-hours", "0", "--max-allocated-bytes", "0"]):
            self.assertEqual(managed.main(), 0)
        argv = ["wiiu_managed_build.py", "build", "--root", str(self.root), "--destination", str(self.destination),
                "--source", str(self.temp), "--inputs", str(self.temp)]
        with (mock.patch.object(sys, "argv", argv),
              mock.patch.object(managed, "build_nightly", side_effect=lambda _: self.run_fixture()),
              mock.patch.object(managed.build_supervision, "is_wsl", return_value=False),
              mock.patch.object(managed.build_closure, "verify_closed", return_value="removed")):
            self.assertEqual(managed.main(), 0)
        self.assertEqual(self.jobs(), [])
        self.assertTrue((self.destination / "build-record.json").is_file())

    def test_unconfigured_root_retains_a_successful_build(self):
        argv = ["wiiu_managed_build.py", "build", "--root", str(self.root), "--destination", str(self.destination),
                "--source", str(self.temp), "--inputs", str(self.temp)]
        with (mock.patch.object(sys, "argv", argv),
              mock.patch.object(managed, "build_nightly", side_effect=lambda _: self.run_fixture())):
            self.assertEqual(managed.main(), 0)
        job, = self.jobs()
        self.assertTrue((job / "completed.json").is_file())
        self.assertFalse(list(self.root.glob(".retention*")))

    def test_retention_writes_a_durable_intent_before_quarantine(self):
        self.run_fixture()
        job, = self.jobs()
        original = managed.write_event

        def disk_full(directory, name, event):
            if name.endswith(".intent.json"):
                raise OSError("fixture journal volume full")
            original(directory, name, event)

        with mock.patch.object(managed, "write_event", side_effect=disk_full):
            report = self.retain_fixture(apply=True)
        self.assertEqual(report["status"], "interrupted")
        self.assertIn("volume full", report["outcomes"][0]["error"])
        self.assertTrue(job.is_dir())
        self.assertFalse(list(self.root.glob(".quarantine-*")))

    def test_fresh_root_rejects_adoption_symlinks_and_a_replaced_lock(self):
        old = self.temp / "old"
        old.mkdir()
        sentinel = old / "private"
        sentinel.write_bytes(b"keep")
        alias = self.temp / "alias"
        alias.symlink_to(old)
        for path in (old, alias):
            with self.assertRaises(FileExistsError):
                managed.provision(path)
        self.assertEqual(sentinel.read_bytes(), b"keep")
        lock = self.root / ".root.lock"
        lock.rename(self.root / ".original-lock")
        lock.touch(mode=0o600)
        with self.assertRaisesRegex(ValueError, "lock identity changed"):
            with managed.locked_root(self.root):
                self.fail("acquired an unrecognized lock")

    def test_build_publishes_four_verified_artifacts_and_records_closed_service(self):
        self.assertEqual(self.run_fixture(), self.destination / "build-record.json")
        job, = self.jobs()
        completed = json.loads((job / "completed.json").read_text())
        for name in managed.ARTIFACTS:
            self.assertEqual((job / "workspace" / name).read_bytes(), (self.destination / name).read_bytes())
            self.assertEqual(completed["sha256"][name], managed.core.file_digest(self.destination / name))
        self.assertEqual(completed["cgroup"], "removed")
        self.assertEqual(completed["invocation"]["invocation"], "a" * 32)

    def test_nonzero_exit_and_mismatched_invocation_are_retained(self):
        for options, message, stage in (({"failure": 4}, "status 4", "supervisor"),
                                        ({"reported_invocation": "b" * 32}, "different service", "service closure")):
            before = set(self.jobs())
            with self.assertRaisesRegex(ValueError, message):
                self.run_fixture(**options)
            retained, = set(self.jobs()) - before
            self.assertTrue((retained / "workspace" / "HorizonWiiU.rpx").is_file())
            self.assertEqual(json.loads((retained / "retained.json").read_text())["stage"], stage)
            self.assertFalse((retained / "completed.json").exists())
            self.assertFalse(self.destination.exists())

    def test_overlapping_or_existing_destination_never_creates_a_job(self):
        for path in (self.root / "invalid", self.root, self.temp):
            with self.subTest(path=path), self.assertRaises(ValueError):
                managed.run_build(self.root, path, mock.Mock())
        self.assertEqual(self.jobs(), [])

    def test_wsl_rejects_a_destination_inside_the_distro_before_creating_a_job(self):
        with self.assertRaisesRegex(ValueError, "outside the distro image"):
            managed.run_build(self.root, self.destination, mock.Mock(), require_windows=True)
        self.assertEqual(self.jobs(), [])

    def test_artifact_verification_rejects_linked_and_inconsistent_evidence(self):
        workspace = self.temp / "test-artifacts"
        workspace.mkdir()
        artifacts(workspace)
        report = workspace / "code-heap.json"
        report.write_text("{}")
        fd = managed.open_directory(workspace)
        try:
            with self.assertRaisesRegex(ValueError, "code heap report differs"):
                managed.verify_artifacts(fd)
            report.rename(self.temp / "sentinel")
            report.symlink_to(self.temp / "sentinel")
            with self.assertRaises(OSError):
                managed.verify_artifacts(fd)
            self.assertEqual((self.temp / "sentinel").read_text(), "{}")
        finally:
            os.close(fd)

    def test_destination_created_during_build_is_preserved(self):
        original = managed.rename_new

        def appeared(parent, stage, name):
            if name == self.destination.name:
                self.destination.mkdir()
                (self.destination / "sentinel").write_bytes(b"keep")
            return original(parent, stage, name)

        with mock.patch.object(managed, "rename_new", side_effect=appeared):
            with self.assertRaisesRegex(ValueError, "artifact promotion"):
                self.run_fixture()
        self.assertEqual(list(self.destination.iterdir()), [self.destination / "sentinel"])
        self.assertEqual((self.destination / "sentinel").read_bytes(), b"keep")
        job, = self.jobs()
        self.assertFalse((job / "completed.json").exists())

    def test_entrypoint_passes_only_the_pinned_builder_and_read_only_inputs(self):
        args = argparse.Namespace(root=self.root, destination=self.destination, source=self.temp,
                                  inputs=self.temp, resources=None, resource_manifest=None)
        command = []
        with mock.patch.object(managed, "run_build", side_effect=lambda root, destination, make, **options: command.extend(
                make(root / "job/workspace"))):
            managed.build_nightly(args)
        self.assertEqual(command[2:], ["--supervise", "--hosted-nightly", str(self.root / "job/workspace"),
                                       "--source", str(self.temp), "--inputs", str(self.temp)])

    @unittest.skipUnless(os.environ.get("HORIZON_TEST_SYSTEMD") == "1",
                         "set HORIZON_TEST_SYSTEMD=1 with a Linux user manager")
    def test_systemd_closes_detached_child_before_publication(self):
        record = self.run_real_build(detach_only=True)
        self.assertEqual(record, self.destination / "build-record.json")
        job, = self.jobs()
        completed = json.loads((job / "completed.json").read_text())
        self.assertIn(completed["cgroup"], ("removed", "empty"))
        self.assert_child_stopped()

    @unittest.skipUnless(os.environ.get("HORIZON_TEST_SYSTEMD") == "1",
                         "set HORIZON_TEST_SYSTEMD=1 with a Linux user manager")
    def test_systemd_cancellation_retains_job_while_reaping_detached_child(self):
        with self.assertRaisesRegex(ValueError, "status 143"):
            self.run_real_build(detach_only=False)
        job, = self.jobs()
        self.assertTrue((job / "retained.json").is_file())
        self.assertFalse((job / "completed.json").exists())
        self.assertFalse(self.destination.exists())
        self.assert_child_stopped()

    @unittest.skipUnless(os.environ.get("HORIZON_TEST_WSL_HOST_PACKAGES") == "1",
                         "set HORIZON_TEST_WSL_HOST_PACKAGES=1 with WSL Windows interop")
    def test_wsl_publishes_and_reopens_packages_on_windows(self):
        python, host = self.host_fixture()
        self.destination = host / "fixture package"
        receipt = self.run_real_build(detach_only=True, host_python=python)
        self.assertEqual(receipt, self.destination / "build-record.json")
        job, = self.jobs()
        completed = json.loads((job / "completed.json").read_text())
        result = completed["artifact_directory"]["windows"]
        self.assertEqual(result["path"], managed.windows_path(self.destination))
        independently_read = subprocess.check_output([python, "-I", "-B", "-c", """
import hashlib, json, sys
from pathlib import Path
print(json.dumps({path.name: hashlib.sha256(path.read_bytes()).hexdigest()
                  for path in Path(sys.argv[1]).iterdir()}))
""", result["path"]], text=True, timeout=15)
        self.assertEqual(json.loads(independently_read), completed["sha256"])
        with self.assertRaisesRegex(ValueError, "already exists"):
            managed.run_build(self.root, self.destination, mock.Mock(), require_windows=True)
        self.assertEqual(self.jobs(), [job])
        bundle = self.destination / managed.native.HOSTED_PACKAGES[1]
        original = bundle.read_bytes()
        bundle.write_bytes(b"invalid fixture package")
        rejected = retention.retain(self.root, retention.Policy(0, 0), apply=True)
        self.assertEqual(rejected["decisions"][0]["action"], "retain")
        self.assertIn("Windows package digest differs", rejected["decisions"][0]["reason"])
        self.assertEqual(self.jobs(), [job])
        bundle.write_bytes(original)
        applied = retention.retain(self.root, retention.Policy(0, 0), apply=True)
        self.assertEqual(len(applied["outcomes"]), 1, applied)
        self.assertEqual(applied["outcomes"][0]["status"], "removed")
        self.assertEqual(self.jobs(), [])
        self.assertEqual(bundle.read_bytes(), original)

    @unittest.skipUnless(os.environ.get("HORIZON_TEST_WSL_HOST_PACKAGES") == "1",
                         "set HORIZON_TEST_WSL_HOST_PACKAGES=1 with WSL Windows interop")
    def test_windows_rename_preserves_a_destination_created_after_staging(self):
        python, host = self.host_fixture()
        source = self.temp / "input packages"
        source.mkdir()
        artifacts(source)
        destination = host / "existing package"
        helper = managed.supervisor.ROOT / "tools/wiiu_host_packages.py"
        with self.assertRaises(FileNotFoundError):
            destination.stat()
        subprocess.run([python, "-I", "-B", "-c", """
import hashlib, runpy, sys
from pathlib import Path
source, destination = map(Path, sys.argv[2:])
helpers = runpy.run_path(sys.argv[1])
digest = {name: hashlib.sha256((source / name).read_bytes()).hexdigest() for name in helpers["FILES"]}
publish = helpers["publish"]
verify = helpers["verify_files"]
def destination_appears(stage, expected):
    verify(stage, expected)
    destination.mkdir()
    (destination / "sentinel").write_bytes(b"keep")
publish.__globals__["verify_files"] = destination_appears
with helpers["open_destination_parent"](destination) as (_, parent):
    pass
try:
    publish(source, destination, parent, "a" * 32, digest)
except OSError as error:
    assert error.winerror in (80, 183)
    assert (destination / "sentinel").read_bytes() == b"keep"
else:
    raise AssertionError("Windows publication replaced an existing directory")
""", *map(managed.windows_path, (helper, source, destination))], check=True, timeout=30)
        self.assertEqual(list(destination.iterdir()), [destination / "sentinel"])
        self.assertEqual((destination / "sentinel").read_bytes(), b"keep")

    @unittest.skipUnless(os.environ.get("HORIZON_TEST_WSL_HOST_PACKAGES") == "1",
                         "set HORIZON_TEST_WSL_HOST_PACKAGES=1 with WSL Windows interop")
    def test_windows_cannot_replace_the_open_stage_with_a_junction(self):
        python, host = self.host_fixture()
        source = self.temp / "input packages"
        source.mkdir()
        artifacts(source)
        destination = host / "published"
        outside = host / "outside"
        outside.mkdir()
        (outside / "sentinel").write_bytes(b"keep")
        helper = managed.supervisor.ROOT / "tools/wiiu_host_packages.py"
        subprocess.run([python, "-I", "-B", "-c", """
import hashlib, runpy, subprocess, sys
from pathlib import Path
source, destination, outside = map(Path, sys.argv[2:])
helpers = runpy.run_path(sys.argv[1])
job = "b" * 32
stage = destination.parent / f".{job}.partial"
junction = destination.parent / "junction"
subprocess.run(["cmd.exe", "/d", "/c", "mklink", "/J", str(junction), str(outside)], check=True)
try:
    assert junction.is_junction()
    digest = {name: hashlib.sha256((source / name).read_bytes()).hexdigest() for name in helpers["FILES"]}
    publish = helpers["publish"]
    with helpers["open_destination_parent"](destination) as (_, parent):
        pass
    junction.rename(stage)
    try:
        publish(source, destination, parent, job, digest)
    except OSError as error:
        assert error.winerror in (80, 183)
    else:
        raise AssertionError("Windows publication reused an existing junction")
    junction = stage.rename(junction)
    original = helpers["artifact_file"]
    swap_rejected = False
    def attempt_swap(handle, name, **options):
        global swap_rejected
        if options.get("write") and not swap_rejected:
            try:
                stage.rename(destination.parent / "displaced")
            except OSError:
                swap_rejected = True
            else:
                junction.rename(stage)
                raise AssertionError("replaced a stage with an open Windows handle")
        return original(handle, name, **options)
    publish.__globals__["artifact_file"] = attempt_swap
    publish(source, destination, parent, job, digest)
    assert swap_rejected
finally:
    if junction.is_junction():
        junction.rmdir()
    if stage.is_junction():
        stage.rmdir()
""", *map(managed.windows_path, (helper, source, destination, outside))], check=True, timeout=30)
        self.assertEqual(list(outside.iterdir()), [outside / "sentinel"])
        self.assertEqual((outside / "sentinel").read_bytes(), b"keep")
        self.assertEqual({path.name for path in destination.iterdir()}, set(managed.ARTIFACTS))

    def host_fixture(self):
        python = shutil.which("python.exe")
        self.assertIsNotNone(python)
        windows_temp = subprocess.check_output([python, "-I", "-B", "-c", "import tempfile; print(tempfile.gettempdir())"],
                                               text=True, timeout=15).strip()
        wsl_temp = subprocess.check_output(["wslpath", "-u", windows_temp], text=True, timeout=15).strip()
        host = tempfile.TemporaryDirectory(prefix="horizon-host-package-test-", dir=wsl_temp)
        self.addCleanup(host.cleanup)
        return python, Path(host.name)

    def assert_child_stopped(self):
        original_pid = (self.temp / "child-ready").read_text()
        status = Path(f"/proc/{original_pid}/status")
        try:
            state = next(line for line in status.read_text().splitlines() if line.startswith("State:"))
        except FileNotFoundError:
            return
        self.assertIn("\tZ", state)

    def run_real_build(self, *, detach_only, host_python=None):
        stub = self.temp / "python.exe"
        interop = (f'if [ "$1" = "-I" ]; then exec {shlex.quote(host_python)} "$@"; fi\n'
                   if host_python else "")
        stub.write_text(f"#!/bin/sh\n{interop}"
                        "printf '{\"distribution\":\"%s\",\"status\":\"ok\",\"volume_free_bytes\":107374182400}\\n' "
                        "\"$WSL_DISTRO_NAME\"\n")
        stub.chmod(0o700)
        ready = self.temp / "child-ready"
        detach = """
from pathlib import Path
import subprocess, sys, time
sys.path.insert(0, sys.argv[2])
from test_managed_build import artifacts
artifacts(Path(sys.argv[3]))
child = '''from pathlib import Path; import os, sys, time
Path(sys.argv[1]).write_text(str(os.getpid()))
time.sleep(120)'''
for_child = (sys.executable, '-c', child, sys.argv[1])
subprocess.Popen(for_child, start_new_session=True, stdin=subprocess.DEVNULL,
                 stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
for _ in range(200):
    if Path(sys.argv[1]).is_file():
        break
    time.sleep(0.01)
else:
    raise SystemExit(2)
if len(sys.argv) > 4:
    time.sleep(120)
"""

        def command(path):
            return [sys.executable, "-B", "-c", detach, str(ready), str(Path(__file__).resolve().parent), str(path),
                    *([] if detach_only else ["wait"])]

        distribution = os.environ["WSL_DISTRO_NAME"] if host_python else "horizon-fixture"
        fixture_env = {"WSL_DISTRO_NAME": distribution, "PATH": str(self.temp) + os.pathsep + os.environ["PATH"]}
        interrupter = None
        if not detach_only:
            interrupter = subprocess.Popen([sys.executable, "-c", """
from pathlib import Path
import os, signal, sys, time
for _ in range(400):
    if Path(sys.argv[1]).is_file():
        os.kill(int(sys.argv[2]), signal.SIGTERM)
        break
    time.sleep(0.02)
""", str(ready), str(os.getpid())])
        try:
            with mock.patch.dict(os.environ, fixture_env):
                return managed.run_build(self.root, self.destination, command, require_windows=bool(host_python))
        finally:
            if interrupter is not None:
                interrupter.terminate()
                interrupter.wait(timeout=5)
