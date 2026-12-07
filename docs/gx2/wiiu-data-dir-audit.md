# Wii U Data-Directory Resolution Audit (`HorizonWiiU` vs `HorizonWiiUExperimental`)

Audit of how the Horizon Wii U RPX/WUHB resolves writable data paths on `/vol/external01` (SD card), so `HorizonWiiU` and `HorizonWiiUExperimental` on `G:\wiiu\apps\` can have strictly isolated writable data roots.

## Summary Finding

**Currently, `HorizonWiiU` and `HorizonWiiUExperimental` will collide on the SD card.**
Every entry point hardcodes `/vol/external01/wiiu/apps/HorizonWiiU` at compile time and ignores `argc`/`argv` (`argv[0]`) and the WUHB/RPX launch path. Launching `G:\wiiu\apps\HorizonWiiUExperimental\HorizonWiiUExperimental.wuhb` (or `.rpx`) will still `chdir` into `/vol/external01/wiiu/apps/HorizonWiiU` and read/write `HorizonWiiU`'s launcher settings, Microsoft account tokens, saves, options, servers, benchmarks, and profile markers.

---

## Hardcoded App-Root Locations

1. **`wiiu/game-bridge/src/lib.rs:57` (`CAFE_APP_ROOT`)**
   - `const CAFE_APP_ROOT: &str = "/vol/external01/wiiu/apps/HorizonWiiU";`
   - `horizon_wiiu_app_run()` (`lib.rs:98`) calls `std::env::set_current_dir(CAFE_APP_ROOT)`.
   - Reused by:
     - `wiiu/game-bridge/hosted.rs:15,33` (`.local/horizon-client/26.3`, `set_current_dir`)
     - `wiiu/game-bridge/night_hosted.rs:82,186` (launcher base, restoring `cwd` after game exit)
     - `wiiu/game-bridge/night_mcp.rs:37` (`Menu::open(Path::new(CAFE_APP_ROOT))`)
     - `wiiu/game-bridge/night_mcp_menu.rs:626` (`launcher/agent-control-hostname.txt`)
2. **`wiiu/game-bridge/main.c:44,83`**
   - `int main(void)` ignores `argc`/`argv` completely.
   - Line 83 logs hardcoded `/vol/external01/wiiu/apps/HorizonWiiU` on `APP_ROOT_FAILED`.
3. **`wiiu/pregame/src/hosted.rs:9-10`**
   - `const ROOT: &str = "/vol/external01/wiiu/apps/HorizonWiiU";`
   - `const RESOURCE_DIR: &str = "/vol/external01/wiiu/apps/HorizonWiiU/.local/horizon-client/26.3";`
4. **`wiiu/loading_host/gx2_profile.c` & `wiiu/loading_host/opaque_tiles.rs`** (via `patches/`)
   - `gx2_profile.c:47`: `#define ROOT PROFILE_VOLUME "/wiiu/apps/HorizonWiiU/"` (reads `gx2-profile.enable`, writes `gx2-profile*.hzp`).
   - `opaque_tiles.rs:13`: `const APP: &str = "/vol/external01/wiiu/apps/HorizonWiiU";` (reads `gx2-profile.enable`).
5. **`control-cemu.json`** (via `patches/69fab597a6f0e8a6ce524d38d1b73e599e343034/0001-cafe-platform.patch`)
   - Hardcoded to `"/vol/external01/wiiu/apps/HorizonWiiU/control-cemu.json"` when `HORIZON_WIIU_CEMU_CONTROL=1`.

---

## Exact Path Resolution Map

### Launcher / App-Root Level (relative to `CAFE_APP_ROOT`)
- **Launcher settings & preferences** (selected instance, profiles, Night server list): `<app_root>/launcher/settings.0.json` (`night_menu.rs:261`)
- **Agent Control TLS/hostname**: `<app_root>/launcher/agent-control-ca.pem`, `<app_root>/launcher/agent-control-hostname.txt` (`night_mcp_menu.rs:341,626`)
- **Accounts / Microsoft tokens**: `<app_root>/private/microsoft` (`night_menu.rs:268`)
- **GX2 profiler markers & captures**: `<app_root>/gx2-profile.enable`, `<app_root>/gx2-profile*.hzp` (`gx2_profile.c`, `opaque_tiles.rs`)
- **Cemu control endpoint**: `<app_root>/control-cemu.json`

### Instance / Game-Root Level (relative to `cwd` = `game_dir`)
`night_menu.rs:290-296` resolves `game_dir(instance)` as:
- `instance == "default"` -> `<app_root>`
- `instance != "default"` -> `<app_root>/instances/<instance>`

`night_hosted.rs:179` calls `std::env::set_current_dir(&launch.game)` before starting `Game`, and restores `CAFE_APP_ROOT` on return (`night_hosted.rs:186`). All game-level files resolve relative to `cwd`:
- **Prepared resources**: `<game_dir>/.local/horizon-client/26.3/`
- **Worlds / saves**: `<game_dir>/saves/<world>/` (`level.dat`, regions, playerdata)
- **Options & configs**: `<game_dir>/options.txt`, `<game_dir>/horizon-graphics.txt`, `<game_dir>/horizon-controller.txt`, `<game_dir>/horizon-player.txt`
- **Multiplayer servers**: `<game_dir>/servers.dat`
- **Other game data**: `<game_dir>/hotbar.nbt`, `<game_dir>/logs/`, `<game_dir>/crash-reports/`, `<game_dir>/screenshots/`, `<game_dir>/benchmarks/`, `<game_dir>/control-lan.json`

### WUHB `/vol/content` Note
- A `.wuhb` bundle mounts read-only bundled assets at `/vol/content`, which is **not writable**. All writable data (saves, accounts, options, `servers.dat`, markers) must live under the SD app directory `/vol/external01/wiiu/apps/<AppDir>/`.

---

## Recommendations for Strict Isolation

1. **Resolve `<app_root>` dynamically at startup (or per-target)**:
   - Update `wiiu/game-bridge/main.c` (`int main(int argc, char **argv)`) to inspect `argv[0]` (under Aroma/HBL, `argv[0]` is typically `sd:/wiiu/apps/<AppDir>/<App>.wuhb` or `/vol/external01/wiiu/apps/<AppDir>/<App>.rpx`). Extract `<AppDir>` and construct `/vol/external01/wiiu/apps/<AppDir>`, falling back to `/vol/external01/wiiu/apps/HorizonWiiU` only if `argv[0]` is empty/unrecognized.
   - Alternatively (or as an explicit build-time override for `HorizonWiiUExperimental`), pass `-DHORIZON_WIIU_APP_DIR="HorizonWiiUExperimental"` / `HORIZON_WIIU_APP_DIR` env var into `game-bridge`, `pregame`, `loading_host`, and `control-cemu.json`.
2. **Thread `<app_root>` through every consumer**:
   - Replace `CAFE_APP_ROOT` constants in `wiiu/game-bridge/src/lib.rs`, `hosted.rs`, `night_hosted.rs`, `night_mcp.rs`, `night_mcp_menu.rs`, `wiiu/pregame/src/hosted.rs`, `wiiu/loading_host/gx2_profile.c`, `wiiu/loading_host/opaque_tiles.rs`, and the `control-cemu.json` path with a single `app_root()` helper.
3. **Copy prepared resources**:
   - `G:\wiiu\apps\HorizonWiiUExperimental\.local\horizon-client\26.3\` must have its own prepared resources (or `HorizonWiiUExperimental` will fail resource validation).
