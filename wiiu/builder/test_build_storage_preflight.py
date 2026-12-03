import contextlib
import io
import unittest
from unittest.mock import patch

import build


class DirectBuildStoragePreflightTests(unittest.TestCase):
    def test_heavy_commands_fail_before_reading_recipe(self):
        commands = (
            ["assemble", "--source", "src", "--output", "out"],
            ["build", "--source", "src", "--output", "out"],
            ["build-game", "--assembly", "src", "--inputs", "inputs", "--output", "out"],
            ["build-hosted", "--assembly", "src", "--inputs", "inputs", "--output", "out"],
            ["assemble-hosted-nightly", "--source", "src", "--inputs", "inputs", "--output", "out"],
            ["build-hosted-nightly", "--source", "src", "--inputs", "inputs", "--output", "out"],
        )
        for command in commands:
            with self.subTest(command=command[0]), patch.object(build.sys, "platform", "linux"), \
                    patch.object(build.storage_preflight, "require_wsl_storage", side_effect=ValueError("storage blocked")) as preflight, \
                    patch.object(build.source, "read_recipe") as recipe, contextlib.redirect_stderr(io.StringIO()) as stderr:
                self.assertEqual(build.main(command), 1)
                preflight.assert_called_once_with()
                recipe.assert_not_called()
                self.assertIn("storage blocked", stderr.getvalue())

    def test_windows_build_keeps_existing_path(self):
        with patch.object(build.sys, "platform", "win32"), \
                patch.object(build.storage_preflight, "require_wsl_storage") as preflight, \
                patch.object(build.source, "read_recipe", side_effect=ValueError("recipe reached")), \
                contextlib.redirect_stderr(io.StringIO()) as stderr:
            self.assertEqual(build.main(["build", "--source", "src", "--output", "out"]), 1)
            preflight.assert_not_called()
            self.assertIn("recipe reached", stderr.getvalue())

    def test_validate_does_not_require_storage_preflight(self):
        with patch.object(build.sys, "platform", "linux"), \
                patch.object(build.storage_preflight, "require_wsl_storage") as preflight, \
                patch.object(build.source, "read_recipe", side_effect=ValueError("recipe reached")), \
                contextlib.redirect_stderr(io.StringIO()) as stderr:
            self.assertEqual(build.main(["validate", "--source", "src"]), 1)
            preflight.assert_not_called()
            self.assertIn("recipe reached", stderr.getvalue())


if __name__ == "__main__":
    unittest.main()
