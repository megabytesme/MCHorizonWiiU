import copy
from datetime import datetime, timezone
import io
import os
from pathlib import Path
import tarfile
import tempfile
import unittest
from types import SimpleNamespace
from unittest.mock import patch

import core
import dependencies
import releases
import source
import native
import workflow


class ReleaseSelectionTests(unittest.TestCase):
    def setUp(self):
        self.catalog, _ = releases.read_catalog()
        self.args = {"builder": "0.6.0", "client": "0.7.0", "patch": "0.4.0",
                     "toolchain": "1.0.0", "channel": "development"}

    def test_exact_compatible_tuple_and_revocation(self):
        rule = releases.resolve(self.catalog, **self.args)
        self.assertEqual(rule["upstream"], "69fab597a6f0e8a6ce524d38d1b73e599e343034")
        for field, value in (("client", "0.6.1"), ("patch", "0.3.0"), ("channel", "nightly"),
                             ("toolchain", "2.0.0"), ("builder", "0.4.0"), ("target", "x86_64")):
            with self.subTest(field=field), self.assertRaisesRegex(ValueError, "compatible"):
                releases.resolve(self.catalog, **dict(self.args, **{field: value}))
        revoked = copy.deepcopy(self.catalog)
        revoked["releases"]["client"]["0.7.0"]["status"] = "revoked"
        with self.assertRaisesRegex(ValueError, "revoked"):
            releases.resolve(revoked, **self.args)

    def test_rejects_rollback_sequence_reuse_and_expiry(self):
        with tempfile.TemporaryDirectory() as scratch:
            state = Path(scratch) / "trust.json"
            now = datetime(2026, 11, 21, tzinfo=timezone.utc)
            older = {
                "sequence": 5,
                "published": "2026-11-20T00:00:00Z",
                "expires": "2027-05-20T00:00:00Z",
            }
            newer = dict(older, sequence=6)
            releases.check_sequence(newer, b"new catalog", state, now)
            releases.check_sequence(newer, b"new catalog", state, now)
            with self.assertRaisesRegex(ValueError, "sequence reuse"):
                releases.check_sequence(newer, b"different", state, now)
            with self.assertRaisesRegex(ValueError, "rollback"):
                releases.check_sequence(older, b"old catalog", state, now)
            with self.assertRaisesRegex(ValueError, "validity interval"):
                releases.check_sequence(newer, b"new catalog", state, datetime(2100, 1, 1, tzinfo=timezone.utc))

    def test_rejects_wrong_abi_before_resolution(self):
        bad = copy.deepcopy(self.catalog)
        bad["compatibility"][0]["bridge_abi"] = 99
        with tempfile.TemporaryDirectory() as scratch:
            catalog = Path(scratch) / "catalog.json"
            core.write_record(catalog, bad)
            with self.assertRaisesRegex(ValueError, "ABI mismatch"):
                releases.read_catalog(catalog)

    def test_new_builder_accepts_only_its_pinned_recipe_contract(self):
        recipe, digest = source.read_recipe(source.MANIFEST)
        hosted, _, _ = native.hosted_inputs(recipe, digest)
        rule = {**self.args, "builder": "0.6.2",
                "upstream": recipe["upstream"]["commit"]}
        workflow.require_recipe_compatibility(recipe, hosted, rule)
        for field, value in (("builder", "0.6.1"), ("client", "0.6.0"),
                             ("patch", "0.3.1"), ("toolchain", "1.1.0"),
                             ("upstream", "0" * 40)):
            with self.subTest(field=field), self.assertRaisesRegex(ValueError, "not implemented"):
                workflow.require_recipe_compatibility(recipe, hosted, {**rule, field: value})
        with self.assertRaisesRegex(ValueError, "not implemented"):
            workflow.require_recipe_compatibility(recipe, {**hosted, "builder": "0.6.2"}, rule)


class CacheTests(unittest.TestCase):
    def test_reject_low_available_space_before_creating_output(self):
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            target = root / "build"
            with patch.object(workflow.os, "statvfs", create=True,
                              return_value=SimpleNamespace(f_bavail=1, f_bfree=99, f_frsize=1024)) as statvfs:
                with self.assertRaisesRegex(ValueError, "needs at least"):
                    workflow.require_space(target, 2048)
            statvfs.assert_called_once_with(root)
            self.assertFalse(target.exists())

    def test_space_query_failure_is_reported(self):
        with tempfile.TemporaryDirectory() as scratch:
            target = Path(scratch) / "build"
            with patch.object(workflow.os, "statvfs", create=True,
                              side_effect=OSError("mount unavailable")):
                with self.assertRaisesRegex(ValueError, "cannot determine available space"):
                    workflow.require_space(target, 1)
            self.assertFalse(target.exists())

    def test_build_preflight_runs_before_release_selection_and_cache_creation(self):
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            cache = root / "cache"
            output = root / "output"
            checked = []

            def require_space(path, minimum):
                checked.append((path, minimum))
                if path == output:
                    raise ValueError("low output space")

            with patch.object(workflow.sys, "platform", "linux"), \
                    patch.object(workflow.build_supervision, "guard"), \
                    patch.object(workflow.core, "isolated", return_value=cache), \
                    patch.object(workflow, "require_space", side_effect=require_space), \
                    patch.object(workflow, "selection") as selection, \
                    patch.object(workflow, "cache_lock") as cache_lock:
                result = workflow.main(["--allow-unsigned", "--cache", str(cache),
                                        "build", "--output", str(output)])

            self.assertEqual(result, 1)
            self.assertEqual(checked, [(cache, workflow.MIN_BUILD_SPACE),
                                       (output, workflow.MIN_BUILD_SPACE)])
            selection.assert_not_called()
            cache_lock.assert_not_called()
            self.assertFalse(cache.exists())
            self.assertFalse(output.exists())

    def test_supervised_build_preserves_arguments_and_checks_all_paths(self):
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            cache, output, tmp, cargo = (root / name for name in ("cache", "output", "temp", "cargo"))
            for path in (cache, output, tmp, cargo):
                path.mkdir()
            argv = ["--allow-unsigned", "--cache", str(cache), "build",
                    "--output", str(output), "--fixed-path"]
            with patch.object(workflow.sys, "platform", "linux"), \
                    patch.dict(os.environ, {"TMPDIR": str(tmp), "CARGO_HOME": str(cargo)}), \
                    patch.object(workflow.build_supervision, "is_wsl", return_value=True), \
                    patch.object(workflow.build_supervision, "cgroup", return_value="/unmanaged"), \
                    patch.object(os, "execv", side_effect=OSError("exec unavailable")) as execute, \
                    patch.object(workflow, "selection") as selection:
                self.assertEqual(workflow.main(argv), 1)
            command = execute.call_args.args[1]
            marker = command.index("--")
            self.assertEqual(command[marker + 4:], argv)
            for path in (cache, output, tmp, cargo, Path("/var/tmp").absolute()):
                self.assertIn(str(path.resolve()), command[:marker])
            selection.assert_not_called()

    def test_supervised_fresh_paths_and_repeated_flags(self):
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            cache, output = root / "new cache", root / "new output"
            argv = ["--supervise", "--cache", str(cache), "--supervise", "build",
                    "--output", str(output)]
            with patch.object(workflow.sys, "platform", "linux"), \
                    patch.object(workflow.build_supervision, "cgroup", return_value="/unmanaged"), \
                    patch.object(os, "execv", side_effect=OSError("exec unavailable")) as execute:
                result = workflow.main(argv)
            self.assertEqual(result, 1)
            command = execute.call_args.args[1]
            marker = command.index("--")
            self.assertIn(str(cache), command[:marker])
            self.assertIn(str(output), command[:marker])
            self.assertEqual(command[marker + 4:], argv)
            self.assertFalse(cache.exists())
            self.assertFalse(output.exists())

    def test_incomplete_download_preserves_existing_file(self):
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            data = b"new trusted archive"
            name = "ring-0.17.14.crate"
            url = f"https://static.crates.io/crates/ring/{name}"
            path = root / name
            path.write_bytes(b"damaged")
            record = {"name": name, "url": url, "sha256": core.digest(data)}

            def interrupted(_):
                raise InterruptedError("network stopped")

            class Response(io.BytesIO):
                def geturl(self):
                    return url

            response = Response(data)
            response.read = interrupted
            with patch.object(dependencies, "urlopen", return_value=response), self.assertRaises(InterruptedError):
                dependencies.get_archive(record, root, offline=False)
            self.assertEqual(path.read_bytes(), b"damaged")
            self.assertEqual(list(root.iterdir()), [path])
            with self.assertRaisesRegex(ValueError, "SHA-256"):
                dependencies.get_archive(record, root, offline=True)
            with patch.object(dependencies, "urlopen", return_value=Response(data)):
                dependencies.get_archive(record, root, offline=False)
            with patch.object(dependencies, "urlopen", side_effect=AssertionError("offline network access")):
                self.assertEqual(dependencies.get_archive(record, root, offline=True).read_bytes(), data)

    def test_an_archive_path_cannot_escape_the_cache(self):
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            archive = root / "demo-1.0.0.crate"
            with tarfile.open(archive, "w:gz") as stream:
                member = tarfile.TarInfo("demo-1.0.0/../../outside")
                member.size = 3
                stream.addfile(member, io.BytesIO(b"bad"))
            output = root / "inside"
            output.mkdir()
            with self.assertRaisesRegex(ValueError, "unsafe relative"):
                dependencies.extract_archive(archive, output)
            self.assertFalse((root / "outside").exists())
