# Antigravity Phase 1 Native Performance Task Registry

- **Repo branch**: `antigravity/native-performance-phase1` (base `2d420f904776b1b7cfc732a15dab47fd6f9abb29`)
- **Worktree**: `C:\dev\personal\MCHorizonWiiU-antigravity`
- **WSL Native Source**: `/var/tmp/antigravity-phase1-20261204/source` (RC70 `8fb25bfa7cf09cb45895fe56205e74a52b379312` baseline)
- **Toolchain**: Cafe 1.1.1 (`/var/tmp/mchorizon-rc70-toolchain-1.1.1/environment.sh`)
- **Artifacts**: `C:\dev\personal\MCHorizonWiiU-artifacts\antigravity-phase1-20261204\`

## File Ownership & Status

| Workstream | Agent / Model | Owned Files | Markers (Default OFF) | Status |
|---|---|---|---|---|
| **M0 Diagnostic Audit** | `cpu-stream` (Gemini 4 Hydrogen Med) | `wiiu/diagnostics/{gx2-drs60/drs_probe.c,gx2-light-packing/main.c,gx2-half20-light/main.c,gx2-solid-display-list/main.c,gx2-world-hiz/main.c}` | N/A | In Progress |
| **A1-A4 MEM1 & Flush** | `gpu-mem1` (Gemini 4 Neon Med) | `wiiu/loading_host/{world_scale.c,world_scale.h,world_scale.rs,loading_host.c,gx2_profile.c,gx2_profile.h}` | `gx2-mem1-tv-depth.enable`, `gx2-mem1-tv-color.enable`, `gx2-mem1-tv-cbdb.enable`, `gx2-mem1-drc-cbdb.enable` (if fits), `gx2-world-setup-flush.enable`, `gx2-tv-post-submit-flush.enable` | Pending |
| **B1-B4 Terrain & Vis** | `terrain-vis` (Gemini 4 Carbon High) | `wiiu/loading_app/src/hosted.rs`, `wiiu/gx2_terrain/{src/lib.rs,terrain.c,terrain.h}`, `wiiu/loading_host/{lib.rs,cave_visibility.rs}`, `crates/horizon-client-render/src/gfx/occlusion.rs` | `gx2-grouped-opaque.enable`, `gx2-opaque-backcull.enable`, `gx2-visgraph-cull.enable`, `gx2-tiled-atlas.enable` | Pending |
| **C1-C4 CPU & Stream** | `cpu-stream` (Gemini 4 Hydrogen Med) | `wiiu/loading_host/{worker_schedule.c,worker_schedule.h}`, `crates/horizon-client-render/src/streaming.rs`, `crates/horizon-client/src/lan/hub.rs`, `crates/horizon-client/src/game/network/{remote/mod.rs,remote_chunks.rs}`, `Cargo.toml` opt-level=2 overlay | `gx2-worker-observe.enable`, `gx2-core-pin.enable`, `gx2-forward-stream.enable`, `opt-level=2` build arm | Pending |
| **Stage B Audit** | `verifier` (Gemini 4 Neon High) | Read-only audit of all patches, builds, and Cemu runs | All | Pending |

## Findings & Receipts
*(Populated as workers complete)*
