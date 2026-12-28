# Building MCHorizonWiiU from Source

This guide covers building the **HorizonWiiU** standalone launcher (`HorizonWiiU.wuhb`), versioned Cafe engines (`horizon-engine-26.3.rpx` and `horizon-engine-26.4.1.rpx`), and custom statically-linked Rust native mods (`kind = "native-mod"`).

## Prerequisites

- **Linux or WSL2 (Ubuntu 24.04 recommended)** with **devkitPro / devkitPPC + WUT (`wut`)**, `cmake`, `ninja`, `git`, and **Python 3.10+**.
- **Rust nightly toolchain** with `rust-src` component for `powerpc-unknown-cafeos` (PowerPC 750CL big-endian).

## 1. Upstream Horizon Patches

Committed Horizon patches live under `patches/`:

| Engine ID | Upstream Commit | Patch Path |
| --- | --- | --- |
| `26.4.1` (Latest) | `02ad9d395efdaf57fb65793063ca027f51be1ee9` | `patches/02ad9d395efdaf57fb65793063ca027f51be1ee9/0001-wiiu-26.4.1-port.patch` |
| `26.3` (Mod Ecosystem) | `c666da0ce8ba97d5542e9d321d40f9df10455e29` | `patches/c666da0ce8ba97d5542e9d321d40f9df10455e29/0001-wiiu-26.3-port.patch` |

Verify or apply a patch against a clean upstream Horizon checkout:

```bash
git -C <horizon-checkout> apply --check /path/to/MCHorizonWiiU/patches/02ad9d395efdaf57fb65793063ca027f51be1ee9/0001-wiiu-26.4.1-port.patch
git -C <horizon-checkout> apply /path/to/MCHorizonWiiU/patches/02ad9d395efdaf57fb65793063ca027f51be1ee9/0001-wiiu-26.4.1-port.patch
```

## 2. Building the Standalone Launcher (`HorizonWiiU.wuhb`)

`HorizonWiiU.wuhb` is built from `wiiu/night_launcher` with `wiiu/builder/standalone_night.cmake` and devkitPro/WUT. It bundles zero game engines and downloads `horizon-engine-<id>.rpx` on demand from `catalog/releases-v1.json`.

## 3. Building Versioned Cafe Engines (`horizon-engine-<id>.rpx`)

Use `tools/build_cafe_game_isolated.sh` or `wiiu/builder/nightly.py` with the pinned catalogs (`catalog/hosted-nightly-2026-12-23.json` for `26.4.1`, `catalog/hosted-nightly-2026-12-20.json` for `26.3`). Post-link RPX relocations and zlib compression are handled by:
- `tools/wiiu_normalize_rpl_relocations.py`
- `tools/wiiu_recompress_rpx.py`

## 4. Compiling Native Rust Mods (`kind = "native-mod"`)

CafeOS requires native code to be statically linked into the engine `.rpx`. To compile custom `native-mod` crates:

1. Place your `horizon-mod.toml` (`kind = "native-mod"`) crate directory or `.hmod` package in your build inputs.
2. Stage and build with `wiiu/builder/native_mods.py` and `wiiu/builder/nightly.py` — the builder wires the crate into `wiiu/loading_app` and links it into `horizon-engine-<id>.rpx`.
3. **Content `.hmod`** and **WASM `.hmod`** (`kind = "wasm-mod"`, precompiled to `pulley32be` by Horizon Night) do not require recompiling — place them in `sd:/wiiu/apps/HorizonWiiU/mods/<engine-id>/` or install them directly from the in-app **Mods** tab.

## 5. Verification & Tests

```bash
# Repository hygiene check
python3 tools/check_public_tree.py

# Engine contract & releases-v1.json schema tests
python3 -m unittest tools/test_engine_contract.py

# Builder unit tests
python3 -m unittest discover -s wiiu/builder -p "test_*.py"
```
