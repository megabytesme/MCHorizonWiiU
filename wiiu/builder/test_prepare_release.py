import importlib.util
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch
import zipfile
from io import BytesIO


ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("prepare_release", ROOT / "tools/prepare_release.py")
prepare_release = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(prepare_release)


class BuilderArchiveTests(unittest.TestCase):
    @patch.dict(os.environ, {"GIT_CONFIG_COUNT": "1", "GIT_CONFIG_KEY_0": "",
                             "GIT_CONFIG_VALUE_0": "fixture"})
    def test_archive_contains_reviewed_managed_builder_sources(self):
        helpers = ("tools/build_cafe_game_isolated.sh",
                   "wiiu/builder/build_supervision.py", "wiiu/builder/storage_preflight.py",
                   "wiiu/builder/build_closure.py", "tools/wiiu_storage_doctor.py",
                   "tools/wiiu_build_supervisor.py", "tools/wiiu_managed_build.py",
                   "tools/wiiu_host_packages.py", "tools/wiiu_build_retention.py", "tools/project_scratch.py")
        with tempfile.TemporaryDirectory() as scratch:
            repository = Path(scratch)
            inventory = "catalog/builder-source-test.json"
            record = {"notes": "docs/releases/builder-test.md",
                      "artifacts": {"sources": {"path": inventory, "commit": "0" * 40}}}
            items = prepare_release.archive_items("builder", record, source_inventory=helpers)
            historical_sources = tuple(name for name in helpers if name != "tools/wiiu_build_retention.py")
            historical = prepare_release.archive_items("builder", record, source_inventory=historical_sources)
            self.assertNotIn("tools/wiiu_build_retention.py", historical)
            directories = {"wiiu/builder", "tools/catalog-signer", "catalog", "docs"}
            for name in items:
                path = repository / name
                if name in directories:
                    path.mkdir(parents=True, exist_ok=True)
                    (path / "placeholder.txt").write_text("fixture\n", encoding="utf-8")
                else:
                    path.parent.mkdir(parents=True, exist_ok=True)
                    path.write_text("fixture\n", encoding="utf-8")
            for name in helpers:
                path = repository / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text("fixture helper\n", encoding="utf-8")
            git_env = {key: value for key, value in os.environ.items()
                       if key != "GIT_CONFIG_COUNT"
                       and not key.startswith(("GIT_CONFIG_KEY_", "GIT_CONFIG_VALUE_"))}
            subprocess.run(["git", "init", "--quiet", str(repository)], check=True, env=git_env)
            subprocess.run(["git", "-C", str(repository), "add", "--", "."], check=True, env=git_env)
            subprocess.run(["git", "-C", str(repository), "-c", "user.name=Test",
                            "-c", "user.email=test@example.invalid", "commit", "--quiet", "-m", "fixture"],
                           check=True, env=git_env)

            archive = subprocess.run(
                ["git", "-C", str(repository), "archive", "--format=zip",
                 "--prefix=mchorizonwiiu-builder-test/", "HEAD", "--",
                 *items],
                check=True, capture_output=True, env=git_env,
            ).stdout

            with zipfile.ZipFile(BytesIO(archive)) as result:
                members = set(result.namelist())
            prefix = "mchorizonwiiu-builder-test/"
            for name in (*helpers, record["notes"], inventory):
                self.assertIn(prefix + name, members)


if __name__ == "__main__":
    unittest.main()
