import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest


@unittest.skipUnless(sys.platform.startswith("linux") and shutil.which("bash"),
                     "requires Linux bash")
class IsolatedBuildScriptTests(unittest.TestCase):
    def test_failed_storage_preflight_creates_no_destination(self):
        root = Path(__file__).resolve().parents[2]
        with tempfile.TemporaryDirectory() as scratch:
            base = Path(scratch)
            bindir = base / "bin"
            bindir.mkdir()
            python = bindir / "python3"
            python.write_text("#!/bin/sh\necho preflight-failed >&2\nexit 1\n", encoding="utf-8")
            python.chmod(0o755)
            destination = base / "missing" / "build"
            env = os.environ.copy()
            env["PATH"] = f"{bindir}{os.pathsep}{env['PATH']}"
            result = subprocess.run(["bash", str(root / "tools/build_cafe_game_isolated.sh"), str(destination), "--source", str(base), "--inputs", str(base)], capture_output=True, text=True, env=env)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("preflight-failed", result.stderr)
            self.assertFalse(destination.parent.exists())

    def test_supervision_wraps_original_arguments_and_checks_storage(self):
        root = Path(__file__).resolve().parents[2]
        script = root / "tools/build_cafe_game_isolated.sh"
        with tempfile.TemporaryDirectory() as scratch:
            base = Path(scratch)
            destination = base / "output space"
            tmp = base / "tmp"
            tmp.mkdir()
            cargo = base / "cargo"
            cargo.mkdir()
            bindir = base / "bin"
            bindir.mkdir()
            capture = base / "args"
            python = bindir / "python3"
            python.write_text("#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$CAPTURE\"\n", encoding="utf-8")
            python.chmod(0o755)
            env = dict(os.environ, PATH=f"{bindir}{os.pathsep}{os.environ['PATH']}",
                       TMPDIR=str(tmp), CARGO_HOME=str(cargo), CAPTURE=str(capture))
            original = ["--hosted", str(destination), "--source", "path with spaces", "--inputs", str(base)]
            result = subprocess.run(["bash", str(script), "--supervise", "--supervise", *original], env=env,
                                    capture_output=True, text=True)
            self.assertEqual(result.returncode, 0, result.stderr)
            args = capture.read_text().splitlines()
            marker = args.index("--")
            self.assertEqual(args[marker + 3:], original)
            for path in (destination, tmp, cargo, Path("/var/tmp")):
                self.assertIn(str(path), args[:marker])

    def test_low_space_uses_destination_volume_and_creates_nothing(self):
        root = Path(__file__).resolve().parents[2]
        script = root / "tools/build_cafe_game_isolated.sh"
        with tempfile.TemporaryDirectory() as scratch:
            base = Path(scratch)
            destination = base / "not-created" / "build output"
            fake_bin = base / "bin"
            fake_bin.mkdir()
            args_file = base / "df-args.txt"
            df = fake_bin / "df"
            df.write_text(
                "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$DF_ARGS_FILE\"\n"
                "printf 'Avail\\n1\\n'\n",
                encoding="utf-8",
            )
            df.chmod(0o755)
            environment = os.environ.copy()
            environment["PATH"] = f"{fake_bin}{os.pathsep}{environment['PATH']}"
            environment["DF_ARGS_FILE"] = str(args_file)

            result = subprocess.run(
                ["bash", str(script), str(destination), "--source", str(base),
                 "--inputs", str(base)],
                capture_output=True, text=True, env=environment, check=False,
            )

            self.assertNotEqual(result.returncode, 0)
            self.assertIn("needs at least", result.stderr)
            self.assertFalse(destination.exists())
            self.assertFalse(destination.parent.exists())
            df_args = args_file.read_text(encoding="utf-8").splitlines()
            self.assertIn("--output=avail", df_args)
            self.assertIn("-B1", df_args)
            self.assertIn(str(base), df_args)


if __name__ == "__main__":
    unittest.main()
