import importlib.util
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import unittest

SPEC = importlib.util.spec_from_file_location('project_scratch', Path(__file__).resolve().parents[2] / 'tools/project_scratch.py')
scratch = importlib.util.module_from_spec(SPEC)
if sys.platform.startswith('linux'):
    SPEC.loader.exec_module(scratch)


@unittest.skipUnless(sys.platform.startswith('linux'), 'Linux-only scratch leases')
class ProjectScratchTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name) / 'scratch'
        scratch.provision(self.root)

    def test_never_adopts_existing_directory(self):
        with self.assertRaises(FileExistsError):
            scratch.provision(self.root)
        untouched = Path(self.temp.name) / 'existing'
        untouched.mkdir()
        with self.assertRaises(FileExistsError):
            scratch.provision(untouched)
        self.assertEqual(list(untouched.iterdir()), [])

    def test_active_lease_then_unleased_and_read_only_inventory(self):
        with scratch.leased_job(self.root) as job:
            (job / 'data').write_text('preserve')
            before = {p.relative_to(self.root) for p in self.root.rglob('*')}
            self.assertEqual(scratch.inventory(self.root), [{'name': job.name, 'status': 'active'}])
            self.assertEqual(before, {p.relative_to(self.root) for p in self.root.rglob('*')})
            self.assertEqual((job / 'data').read_text(), 'preserve')
        self.assertEqual(scratch.inventory(self.root), [{'name': job.name, 'status': 'unleased'}])
        self.assertTrue(job.exists())

    def test_unmarked_and_symlink_never_adopted(self):
        fake = self.root / ('a' * 32)
        fake.mkdir()
        outside = Path(self.temp.name) / 'outside'
        outside.mkdir()
        (self.root / ('b' * 32)).symlink_to(outside, target_is_directory=True)
        result = scratch.inventory(self.root)
        self.assertEqual([item['status'] for item in result], ['excluded', 'excluded'])
        self.assertEqual(list(outside.iterdir()), [])
        with self.assertRaises(OSError):
            scratch.inventory(self.root / ('b' * 32))

    def test_run_leased_normal_exit_and_timeout_validation(self):
        path, result = scratch.run_leased(self.root, [sys.executable, '-c', "from pathlib import Path; Path('ok').write_text('done')"], timeout=5)
        self.assertEqual(result, 0)
        self.assertEqual((path / 'ok').read_text(), 'done')
        self.assertEqual(scratch.inventory(self.root)[0]['status'], 'unleased')
        with self.assertRaises(subprocess.TimeoutExpired):
            scratch.run_leased(self.root, [sys.executable, '-c', 'import time; time.sleep(5)'], timeout=0.1)
        self.assertTrue(all(item['status'] == 'unleased' for item in scratch.inventory(self.root)))
        for timeout in (0, -1, 86401, True):
            with self.subTest(timeout=timeout), self.assertRaises(ValueError):
                scratch.run_leased(self.root, ['true'], timeout=timeout)

    def test_child_keeps_lease_after_runner_is_killed(self):
        script = Path(scratch.__file__)
        child_code = "import os,time; print(os.getcwd(),flush=True); time.sleep(3)"
        runner_code = "import importlib.util,sys; s=importlib.util.spec_from_file_location('p',sys.argv[1]); m=importlib.util.module_from_spec(s); s.loader.exec_module(m); m.run_leased(sys.argv[2],[sys.executable,'-c',sys.argv[3]],timeout=10)"
        runner = subprocess.Popen([sys.executable, '-c', runner_code, str(script), str(self.root), child_code], stdout=subprocess.PIPE, text=True)
        try:
            job = Path(runner.stdout.readline().strip())
            self.assertEqual(scratch.inventory(self.root)[0]['status'], 'active')
            runner.kill()
            runner.wait(timeout=5)
            self.assertEqual(scratch.inventory(self.root)[0]['status'], 'active')
            deadline = time.monotonic() + 6
            while scratch.inventory(self.root)[0]['status'] == 'active' and time.monotonic() < deadline:
                time.sleep(0.05)
            self.assertEqual(scratch.inventory(self.root)[0]['status'], 'unleased')
            self.assertTrue(job.exists())
        finally:
            if runner.poll() is None:
                runner.kill()
                runner.wait()
            runner.stdout.close()

    def test_cooperative_grandchild_keeps_inherited_lease(self):
        code = "import os,subprocess,sys; fd=int(os.environ['HORIZON_WIIU_SCRATCH_LEASE_FD']); subprocess.Popen([sys.executable,'-c','import time; time.sleep(2)'], pass_fds=(fd,))"
        path, result = scratch.run_leased(self.root, [sys.executable, '-c', code], timeout=5)
        self.assertEqual(result, 0)
        self.assertEqual(scratch.inventory(self.root)[0]['status'], 'active')
        deadline = time.monotonic() + 5
        while scratch.inventory(self.root)[0]['status'] == 'active' and time.monotonic() < deadline:
            time.sleep(0.05)
        self.assertEqual(scratch.inventory(self.root)[0]['status'], 'unleased')
        self.assertTrue(path.exists())

    def test_uncooperative_descendant_and_outside_reader_are_not_deletion_proof(self):
        ready = Path(self.temp.name) / 'ready'
        release = Path(self.temp.name) / 'release'
        done = Path(self.temp.name) / 'done'
        descendant = (
            "import pathlib,sys,time; "
            "ready,release,done=map(pathlib.Path,sys.argv[1:]); "
            "f=open('payload','w'); f.write('in use'); f.flush(); ready.touch(); "
            "exec('while not release.exists():\\n time.sleep(0.02)'); "
            "f.close(); done.touch()"
        )
        parent = (
            "import pathlib,subprocess,sys,time; "
            "subprocess.Popen([sys.executable,'-c',sys.argv[1],*sys.argv[2:]], "
            "stdin=subprocess.DEVNULL,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL); "
            "ready=pathlib.Path(sys.argv[2]); "
            "exec('while not ready.exists():\\n time.sleep(0.02)')"
        )
        try:
            job, status = scratch.run_leased(
                self.root, [sys.executable, '-c', parent, descendant, str(ready), str(release), str(done)],
                timeout=5)
            self.assertEqual(status, 0)
            self.assertEqual(scratch.inventory(self.root)[0]['status'], 'unleased')
            with (job / 'payload').open() as outside_reader:
                self.assertEqual(outside_reader.read(), 'in use')
                self.assertFalse(scratch.audit_job(self.root, job.name)['deletion_authorized'])
                self.assertFalse(done.exists())
        finally:
            release.touch()
            deadline = time.monotonic() + 5
            while ready.exists() and not done.exists() and time.monotonic() < deadline:
                time.sleep(0.02)
            if ready.exists():
                self.assertTrue(done.exists(), 'fixture descendant did not exit')

    def test_audit_is_bounded_read_only_and_does_not_follow_links(self):
        outside = Path(self.temp.name) / 'outside'
        outside.mkdir()
        (outside / 'valuable').write_text('keep')
        with scratch.leased_job(self.root) as job:
            (job / 'nested').mkdir()
            (job / 'nested' / 'file').write_text('inside')
            (job / 'link').symlink_to(outside, target_is_directory=True)
            before = {p.relative_to(self.root) for p in self.root.rglob('*')}
            audit = scratch.audit_job(self.root, job.name)
            self.assertEqual(audit['lease'], 'active')
            self.assertTrue(audit['complete'])
            self.assertEqual(audit['symlinks'], 1)
            self.assertFalse(audit['deletion_authorized'])
            self.assertEqual(before, {p.relative_to(self.root) for p in self.root.rglob('*')})
            self.assertEqual((outside / 'valuable').read_text(), 'keep')
            limited = scratch.audit_job(self.root, job.name, max_entries=1)
            self.assertFalse(limited['complete'])
            self.assertLessEqual(limited['entries'], 1)
            self.assertFalse(scratch.audit_job(self.root, job.name, max_depth=0)['complete'])
        self.assertEqual(scratch.audit_job(self.root, job.name)['lease'], 'unleased')
        self.assertFalse(scratch.audit_job(self.root, job.name)['deletion_authorized'])

    def test_audit_rejects_unrecognized_jobs_and_invalid_bounds(self):
        fake = self.root / ('a' * 32)
        fake.mkdir()
        with self.assertRaises((ValueError, OSError)):
            scratch.audit_job(self.root, fake.name)
        with scratch.leased_job(self.root) as job:
            for name in ('../outside', '', 'A' * 32):
                with self.subTest(name=name), self.assertRaises(ValueError):
                    scratch.audit_job(self.root, name)
            for limit in (0, 100001, True):
                with self.subTest(limit=limit), self.assertRaises(ValueError):
                    scratch.audit_job(self.root, job.name, max_entries=limit)

    def test_audit_reports_file_sizes_links_and_special_files(self):
        with scratch.leased_job(self.root) as job:
            payload = job / 'payload'
            payload.write_bytes(b'hello')
            os.link(payload, job / 'hardlink')
            os.mkfifo(job / 'fifo')
            (job / 'symlink').symlink_to(payload)
            result = scratch.audit_job(self.root, job.name)
            marker = job / '.scratch-job'
            self.assertEqual(result['logical_bytes'], len(scratch.JOB_MARKER) + 10)
            self.assertEqual(result['allocated_bytes'], marker.stat().st_blocks * 512 + payload.stat().st_blocks * 1024)
            self.assertEqual(result['regular_files'], 3)
            self.assertEqual(result['hardlinked_files'], 2)
            self.assertEqual(result['special_files'], 1)
            self.assertEqual(result['symlinks'], 1)
            self.assertFalse(result['deletion_authorized'])
            self.assertEqual(payload.read_bytes(), b'hello')

    def test_interrupted_holder_releases_lock_without_removing_job(self):
        script = Path(scratch.__file__)
        code = "import importlib.util,sys,time; s=importlib.util.spec_from_file_location('p',sys.argv[1]); m=importlib.util.module_from_spec(s); s.loader.exec_module(m); c=m.leased_job(sys.argv[2]); p=c.__enter__(); print(p,flush=True); time.sleep(60)"
        child = subprocess.Popen([sys.executable, '-c', code, str(script), str(self.root)], stdout=subprocess.PIPE, text=True)
        try:
            job = Path(child.stdout.readline().strip())
            self.assertEqual(scratch.inventory(self.root)[0]['status'], 'active')
            child.kill()
            child.wait(timeout=5)
            self.assertEqual(scratch.inventory(self.root)[0]['status'], 'unleased')
            self.assertTrue(job.is_dir())
        finally:
            if child.poll() is None:
                child.kill()
                child.wait()
            child.stdout.close()


if __name__ == '__main__':
    unittest.main()
