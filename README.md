# MCHorizonWiiU

**MCHorizonWiiU** is an unofficial Nintendo Wii U (CafeOS / Aroma) port of [Horizon](https://github.com/horizon-rust/horizon), a Minecraft: Java Edition client written in Rust.

**Disclaimer:** This is an unofficial community project. It is not affiliated with or endorsed by Mojang Studios, Microsoft, or Nintendo. Minecraft, Wii U, and their related names are trademarks of their respective owners.

---

## Downloads (Two-Track Releases)

MCHorizonWiiU decouples **Launcher releases (Track A)** from **Per-Engine releases (Track B)** ([docs/releasing.md](docs/releasing.md)):

### Track A — Evergreen Launcher Downloads (`Latest`)
- **SD Card Bundle:** [MCHorizonWiiU-SD.zip](https://github.com/MegaBytesMe/MCHorizonWiiU/releases/latest/download/MCHorizonWiiU-SD.zip)
- **Standalone Launcher (`wiiu/apps/MCHorizonWiiU/MCHorizonWiiU.wuhb`):** [MCHorizonWiiU.wuhb](https://github.com/MegaBytesMe/MCHorizonWiiU/releases/latest/download/MCHorizonWiiU.wuhb)

### Track B — Individual Engine Releases
Horizon Night downloads engines and parity oracles automatically in-app, or you can grab them directly:

| Engine | Channel | Release | Direct RPX |
| --- | --- | --- | --- |
| **Minecraft 26.4.1 Engine v1.0.3** | `latest` | [`engine-26.4.1-v1.0.3`](https://github.com/MegaBytesMe/MCHorizonWiiU/releases/tag/engine-26.4.1-v1.0.3) | [`horizon-engine-26.4.1.rpx`](https://github.com/MegaBytesMe/MCHorizonWiiU/releases/download/engine-26.4.1-v1.0.3/horizon-engine-26.4.1.rpx) |
| **Minecraft 26.3 Engine v1.0.3** | `legacy-mods` | [`engine-26.3-v1.0.3`](https://github.com/MegaBytesMe/MCHorizonWiiU/releases/tag/engine-26.3-v1.0.3) | [`horizon-engine-26.3.rpx`](https://github.com/MegaBytesMe/MCHorizonWiiU/releases/download/engine-26.3-v1.0.3/horizon-engine-26.3.rpx) |

---

## Self-Sufficient Unified Launcher (**Horizon Night**)

Drop a single **`HorizonWiiU.wuhb`** onto your Wii U SD card — zero PC compiler required for normal play:

```text
sd:/wiiu/apps/HorizonWiiU/
├── HorizonWiiU.wuhb                 # Horizon Night launcher + pulley32be WASM precompiler
├── engines/
│   ├── 26.4.1/
│   │   ├── engine.json              # Shared v1 engine contract manifest
│   │   └── horizon-engine-26.4.1.rpx
│   └── 26.3/
│       ├── engine.json
│       └── horizon-engine-26.3.rpx
├── .local/horizon-client/
│   ├── 26.4.1/
│   │   ├── horizon-data.bin         # HZDATA v2 packed Minecraft assets
│   │   └── horizon-resources.json
│   └── 26.3/
│       ├── horizon-data.bin
│       └── horizon-resources.json
├── mods/
│   ├── 26.4.1/                      # Version-scoped Content & WASM .hmod files
│   └── 26.3/
├── cache/pulley32be/                # Night-precompiled <sha256>.cwasm cache
├── saves/                           # Player worlds (DataVersion downgrade-protected)
└── private/                         # Encrypted Microsoft OAuth/PIN & Native MCP vaults
```

### Key Features
- **Version-Centric Home Dock (TV + GamePad):** Use `[ZL]` / `[ZR]` to switch engines on the Home pill (`Minecraft 26.4.1 Engine v1.0.3` by default, or `Minecraft 26.3 Engine v1.0.3`), press `[Y]` or tap the pill to open the Engine Picker/Downloader, and press `[A]` for the contextual action (`Download Engine` -> `Prepare Assets` -> `PLAY`).
- **In-App Engine & Launcher Downloads:** Fetches `catalog/releases-v1.json` on startup (with graceful offline fallback) and downloads engine `.rpx` files or `HorizonWiiU.wuhb` updates over HTTPS with SHA-256 verification and CafeOS-safe unlink-before-rename.
- **Night-Precompiled `pulley32be` WASM Mods:** `HorizonWiiU.wuhb` precompiles `.hmod` `mod.wasm` modules to `cache/pulley32be/<sha256>.cwasm` before chain-loading, keeping Cranelift out of the game engine `.rpx`s so `horizon-engine-26.3.rpx` and `horizon-engine-26.4.1.rpx` run sandboxed WASM mods inside the physical `WUP-N-HASP` code-heap budget (`19` RPL imports).
- **On-Device Streaming `HZDATA v2` Asset Preparer & Mod Browser:** Prepare Minecraft assets directly on-console from Mojang's CDN (with a bounded `<= 64 MiB` working RAM window, or import PC-prepared `horizon-data.bin`) and browse/install compatible mods from `horizon-rust/horizon-mods`.
- **Microsoft OAuth / PIN Vault & Native MCP Agent Control:** Secure per-profile accounts and optional local HTTPS Agent Control with GamePad approval.

---

## Shared `engine.json` Contract

MCHorizonWiiU and MCHorizonUWP share one identical cross-platform engine contract:
- Specification: [docs/engine-contract.md](docs/engine-contract.md)
- JSON Schema: [catalog/engine-contract.schema.json](catalog/engine-contract.schema.json)
- Release Catalog: [catalog/releases-v1.json](catalog/releases-v1.json)

Horizon Night enforces `launcher_abi_min <= LAUNCHER_ABI <= launcher_abi_max` (`LAUNCHER_ABI = 1`) and displays **`Launcher Update Required`** instead of chain-loading incompatible engines.

---

## Building From Source (Optional — For Developers & Baked Native Mods)

See [docs/building.md](docs/building.md) for the WSL CafeOS toolchain (`powerpc-nintendo-cafe`, WUT, `wuhbtool`), upstream patches, and compile-time native Rust mod baking (`kind = "native-mod"`).

---

## Licensing

MCHorizonWiiU uses a split licensing model:
- **MCHorizonWiiU original code** (`wiiu/`, `tools/`, `docs/`) and pre-`59dff1a36bb` patches are licensed under the **MIT License** ([LICENSE](LICENSE)).
- **Post-`fb1135c6020` upstream Horizon engine patches & builds** (including `26.3` / `c666da0` and `26.4.1` / `02ad9d3`) are licensed under **LGPL-3.0-or-later** ([LICENSES/LGPL-3.0.txt](LICENSES/LGPL-3.0.txt) and [LICENSES/GPL-3.0.txt](LICENSES/GPL-3.0.txt)).

See [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) for full third-party attribution.
