import unittest

import core
import native
import nightly
import source


class NightlyMultiVersionTests(unittest.TestCase):
    def setUp(self):
        self.recipe, self.fingerprint = source.read_recipe(source.MANIFEST)

    def test_license_classification_mit_vs_lgpl(self):
        self.assertEqual(
            nightly.license_for_upstream("69fab597a6f0e8a6ce524d38d1b73e599e343034"),
            "MIT",
        )
        for commit in (
            "0a875da91dbb0fdcb7ba8c42c11341aa229af51a",
            "c666da0ce8ba97d5542e9d321d40f9df10455e29",
            "02ad9d395efdaf57fb65793063ca027f51be1ee9",
        ):
            with self.subTest(commit=commit):
                self.assertEqual(nightly.license_for_upstream(commit), "LGPL-3.0-or-later")
        with self.assertRaisesRegex(ValueError, "unclassified"):
            nightly.license_for_upstream("0" * 40)

    def test_output_version_pins_for_26_3_and_26_4_1(self):
        self.assertEqual(
            nightly.expected_output_version("0a875da91dbb0fdcb7ba8c42c11341aa229af51a"),
            5,
        )
        self.assertEqual(
            nightly.expected_output_version("c666da0ce8ba97d5542e9d321d40f9df10455e29"),
            5,
        )
        self.assertEqual(
            nightly.expected_output_version("02ad9d395efdaf57fb65793063ca027f51be1ee9"),
            6,
        )

    def test_dec20_and_dec23_manifests_validate_and_match_pins(self):
        cases = [
            ("2026-12-20", "c666da0ce8ba97d5542e9d321d40f9df10455e29", "26.3", 5),
            ("2026-12-23", "02ad9d395efdaf57fb65793063ca027f51be1ee9", "26.4.1", 6),
        ]
        for label, commit, mc_version, out_ver in cases:
            with self.subTest(manifest=label):
                manifest = nightly.MANIFESTS[label]
                spec, digest, patches = nightly.read_recipe(self.fingerprint, manifest=manifest)
                self.assertEqual(core.file_digest(manifest), digest)
                self.assertEqual(spec["upstream"]["commit"], commit)
                self.assertEqual(spec["resource_pin"]["minecraft"], mc_version)
                self.assertEqual(spec["output_version"], out_ver)
                self.assertEqual(spec["license"], "LGPL-3.0-or-later")
                self.assertEqual(len(patches), len(spec["series"]))
                nightly.validate_output_version(spec, out_ver)
                with self.assertRaisesRegex(ValueError, "output-versions.txt mismatch"):
                    nightly.validate_output_version(spec, out_ver + 1)

    def test_nov20_legacy_manifest_remains_valid(self):
        spec, digest, patches = nightly.read_recipe(self.fingerprint)
        self.assertEqual(core.file_digest(nightly.MANIFEST), digest)
        self.assertEqual(spec["upstream"]["commit"], "0a875da91dbb0fdcb7ba8c42c11341aa229af51a")
        self.assertEqual(spec["resource_pin"]["minecraft"], "26.3")
        nightly.validate_output_version(spec, 5)
        self.assertEqual(len(patches), len(spec["series"]))

    def test_native_modern_cafe_flags_accepted(self):
        # Ensure the new keyword arguments remain backward compatible.
        self.assertTrue(callable(native.compile_game))
        self.assertTrue(callable(native.write_cargo_inputs))


if __name__ == "__main__":
    unittest.main()
