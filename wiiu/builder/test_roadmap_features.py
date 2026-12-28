"""Unit tests for Sprint A + Sprint B Wii U roadmap features:
- W3 boot splash image wiring (no boot audio)
- W6 Builder compile-time native-mod (.hmod) static linking & registry lookup
"""
from __future__ import annotations

import tempfile
import unittest
import zipfile
from pathlib import Path

import native
import native_mods

ROOT = Path(__file__).resolve().parents[2]


class BootSplashTests(unittest.TestCase):
    def test_default_boot_splash_assets_exist_and_wire_wuhbtool_flags(self) -> None:
        boot_dir = ROOT / "wiiu" / "assets" / "boot"
        for name in ("iconTex.png", "bootTvTex.png", "bootDrcTex.png"):
            self.assertTrue((boot_dir / name).is_file(), f"missing {name}")
        args = native.boot_splash_args(boot_dir)
        self.assertIn("--author=MCHorizonPorts", args)
        self.assertTrue(any(a.startswith("--icon=") and a.endswith("iconTex.png") for a in args))
        self.assertTrue(any(a.startswith("--tv-image=") and a.endswith("bootTvTex.png") for a in args))
        self.assertTrue(any(a.startswith("--drc-image=") and a.endswith("bootDrcTex.png") for a in args))
        # Explicit constraint: NO bootSound.btsnd / startup audio flags.
        self.assertFalse(any("btsnd" in a.lower() or "sound" in a.lower() for a in args))

    def test_missing_boot_assets_fall_back_gracefully(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            args = native.boot_splash_args(Path(tmp))
            self.assertEqual(args, ["--author=MCHorizonPorts"])

    def test_boot_splash_generator_and_night_engine_contract_are_version_agnostic(self) -> None:
        gen_src = (ROOT / "tools" / "generate_boot_assets.py").read_text(encoding="utf-8")
        for forbidden in ("Unified Launcher", "26.3", "26.4.1"):
            self.assertNotIn(forbidden, gen_src)
        reg_src = (ROOT / "wiiu" / "night_launcher" / "src" / "engine_registry.rs").read_text(
            encoding="utf-8"
        )
        self.assertIn("ENGINE_CONTRACT_VERSION: u32 = 1", reg_src)
        self.assertIn("engine.json", reg_src)
        for forbidden in ('"26.3"', '"26.4.1"'):
            self.assertNotIn(forbidden, reg_src)


class NativeModBuilderTests(unittest.TestCase):
    def _make_hmod(self, path: Path, mod_id: str = "sample_native", kind: str = "native-mod") -> Path:
        with zipfile.ZipFile(path, "w") as zf:
            zf.writestr(
                "horizon-mod.toml",
                f'[mod]\nid = "{mod_id}"\nversion = "1.2.3"\nkind = "{kind}"\n',
            )
            zf.writestr(
                "Cargo.toml",
                f'[package]\nname = "{mod_id.replace("_", "-")}"\nversion = "1.2.3"\nedition = "2021"\n',
            )
            zf.writestr("src/lib.rs", "pub fn hooks() {}\n")
        return path

    def test_stage_native_mod_from_hmod_zip(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            hmod = self._make_hmod(root / "sample_native.hmod")
            staged_src = root / "src"
            tpl_dir = staged_src / "crates" / "horizon-client" / "src"
            tpl_dir.mkdir(parents=True)
            (tpl_dir / "native_mod_entry.rs.template").write_text(
                "/* MOD_ENTRIES */\n/* MOD_SLOTS */\n/* MOD_REDIRECTS */\n/* BUILT_MODS */\n/* NATIVE_BUILD */\n",
                encoding="utf-8",
            )
            manifest = root / "Cargo.toml"
            manifest.write_text("[package]\nname = \"app\"\n\n[dependencies]\nlog = \"0.4\"\n", encoding="utf-8")

            records = native_mods.stage_native_mods(root / "build", staged_src, [hmod], manifest, build_id="wiiu-26.3")
            self.assertEqual(len(records), 1)
            self.assertEqual(records[0]["id"], "sample_native")
            self.assertEqual(records[0]["crate_name"], "sample-native")
            self.assertIn('sample-native = { path = "', manifest.read_text(encoding="utf-8"))
            generated = Path(records[0]["generated_entry"]).read_text(encoding="utf-8")
            self.assertIn('"sample_native" => sample_native::hooks,', generated)
            self.assertIn("wiiu-26.3", generated)

    def test_rejects_non_native_mod_kind(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            hmod = self._make_hmod(root / "content.hmod", mod_id="content_only", kind="mod")
            with self.assertRaises(ValueError):
                native_mods.inspect_native_mod(hmod, extract_root=root / "ext")

    def test_rejects_zip_path_traversal(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            bad = root / "evil.hmod"
            with zipfile.ZipFile(bad, "w") as zf:
                zf.writestr("../escape.txt", "nope")
            with self.assertRaises(ValueError):
                native_mods.inspect_native_mod(bad, extract_root=root / "ext")

    def test_registry_lookup_if_present(self) -> None:
        reg = ROOT.parent / "orchestration" / "horizon-mods-registry"
        if not (reg / "mods" / "cobblemon.toml").is_file():
            self.skipTest("local horizon-mods-registry not present")
        entry = native_mods.resolve_registry_entry("cobblemon", reg, game_version="26.3")
        self.assertEqual(entry["id"], "cobblemon")
        self.assertEqual(entry["kind"], "native-mod")
        self.assertEqual(entry["game"], "26.3")


if __name__ == "__main__":
    unittest.main()
