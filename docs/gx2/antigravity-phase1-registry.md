# Antigravity Phase 1 Native Performance Task Registry

- **Repo branch**: `antigravity/native-performance-phase1` (base `2d420f904776b1b7cfc732a15dab47fd6f9abb29`, upstream Horizon `0a875da91dbb0fdcb7ba8c42c11341aa229af51a`)
- **Worktree**: `C:\dev\personal\MCHorizonWiiU-antigravity`
- **WSL Native Source**: `/var/tmp/antigravity-phase1-20261204/source` (RC70 `d10f35baf855218067c9c57c299f46bf896e8346` / `8fb25bfa7cf09cb45895fe56205e74a52b379312` baseline)
- **Toolchain**: Cafe 1.1.1 (`/var/tmp/mchorizon-rc70-toolchain-1.1.1/environment.sh`)
- **Artifacts**: `C:\dev\personal\MCHorizonWiiU-artifacts\antigravity-phase1-20261204\`

## File Ownership & Status

| Workstream | Agent / Model | Owned Files | Markers (Default OFF) | Status |
|---|---|---|---|---|
| **M0 Diagnostic Audit** | `cpu-stream` (Gemini 4 Hydrogen Med) | `wiiu/diagnostics/{gx2-drs60/{drs_probe.c,host_retire_test.c},gx2-light-packing/main.c,gx2-half20-light/main.c,gx2-solid-display-list/main.c,gx2-world-hiz/main.c}` | N/A | **Verified PASS** (7/7 host retire tests; 0 `submitted > before` remaining) |
| **A1-A4 MEM1 & Flush** | `gpu-mem1` (Gemini 4 Neon Med) | `wiiu/loading_host/{world_scale.c,world_scale.h,world_scale.rs,loading_host.c,gx2_profile.c,gx2_profile.h}` | `gx2-mem1-tv-depth.enable`, `gx2-mem1-tv-color.enable`, `gx2-mem1-tv-cbdb.enable`, `gx2-mem1-drc-cbdb.enable`, `gx2-world-setup-flush.enable`, `gx2-tv-post-submit-flush.enable` | **Verified PASS** (11/11 host C, 2/2 Rust, Cemu `mem1-tv-cbdb` + `flush-pin-observe`) |
| **B1-B4 Terrain & Vis** | `terrain-vis` (Gemini 4 Carbon High) | `wiiu/loading_app/src/hosted.rs`, `wiiu/gx2_terrain/{src/lib.rs,terrain.c,terrain.h}`, `wiiu/loading_host/{lib.rs,cave_visibility.rs}`, `crates/horizon-client-render/src/gfx/occlusion.rs` | `gx2-grouped-opaque.enable`, `gx2-opaque-backcull.enable`, `gx2-visgraph-cull.enable`, `gx2-tiled-atlas.enable` | **Verified PASS** (20/20 terrain, 24/24+2 occlusion, Cemu `grouped-opaque`, `visgraph-cull`, `tiled-atlas`) |
| **C1-C4 CPU & Stream** | `cpu-stream` (Gemini 4 Hydrogen Med) | `crates/horizon-client-platform/src/cafe_profile.rs`, `wiiu/loading_host/{worker_schedule.c,worker_schedule.h}`, `crates/horizon-client-render/src/streaming.rs`, `crates/horizon-client/src/lan/hub.rs`, `crates/horizon-client/src/game/network/{remote/mod.rs,remote_chunks.rs}`, `04-cargo-opt2-profile.toml` | `gx2-worker-observe.enable`, `gx2-core-pin.enable`, `gx2-forward-stream.enable`, selective `opt-level = 2` build | **Verified PASS** (`phase1-opt2` 5.77 MiB headroom; Cemu `flush-pin-observe`, `forward-stream`, `opt2-smoke`) |
| **Stage B Audit** | `verifier-p1` (Gemini 4 Neon High) | Read-only audit of M0, all patches (`01`-`04`), builds, and 8 Cemu arms | All | **Final Verdict: PASS (0 blockers)** |

## Native Packages & Aroma Code-Heap

| Build Arm | Profile | `HorizonWiiU.rpx` Size & SHA-256 | `HorizonWiiU.wuhb` Size & SHA-256 | `remaining_bytes` (Gate >= 3 MiB) |
|---|---|---|---|---|
| `phase1-oz` | Workspace `-Oz` | `37,930,698 B` (`87adbf637edb3a3cefa875b56efcb31d78390af7388425165829c99c7e85a383`) | `37,931,516 B` (`314eec785412be46e9afe17b833c23fa3edf64a1eafa881c37a9c1606c02e037`) | `12,325,632 B` (**11.75 MiB**) |
| `phase1-opt2` | Selective `opt-level = 2` (`horizon-client-render`, `horizon-core`, `glam`, `horizon-terrain-data`; `horizon-world` at `-Oz`) | `40,641,794 B` (`e1e36ab5eb02f411c45f3b591a454fb40becbf6261d51a78c83c4573132bc577`) | `40,642,612 B` (`ebd72555bde8769b6d0d0cdb0b2bdf66419f7aa0f5d718df3a8e080dad12b521`) | `6,052,608 B` (**5.77 MiB**) |

- **Physical Qualification Runbook & Analyzer:** [phase1-physical-qualification-batch.md](phase1-physical-qualification-batch.md), [phase1_physical_analyze.py](../../tools/phase1_physical_analyze.py), [test_phase1_physical_analyze.py](../../tools/test_phase1_physical_analyze.py) (3/3 unit tests passed).
- **Complete-Pass Cemu Qualification (`cemu-final/`):** All 7 arms (`t1-stock-control`, `t2-mem1-tv-cbdb`, `t3-opt2-control`, `t4-grouped-opaque-only`, `t5-grouped-opaque-backcull`, `t6-tiled-atlas`, `t7-visgraph-cull`) passed with `gx2-screen-overlays.enable` active (`omitted_passes=0x0` in all steady-state gameplay windows), `bulk_free=234880920`, `save_barrier_ok=true`, `exit_zero_ok=true`, and crisp Village visual parity.

## Cemu Village Qualification Matrix (`Cemu-v2.6-rc70-4d0a4885.exe`, `--cpu-mode multi`)

All 8 arms verified `1440x809` TV + `641x360` GamePad world targets, distinct `1920x1080` + `854x480` PNG captures, `hosted save barrier completed`, `hosted.after_game_drop bulk_free=234880920 bulk_largest=234880896`, and `coreinit.exit(0)`:

| Arm | Build (RPX SHA-256) | Markers | `eligible_wall_fraction` | Verified Key Receipts |
|---|---|---|---|---|
| `stock-control` | `phase1-oz` (`42ee66a9...`) | *(none)* | `0.3632` | 0 Phase 1 switches active |
| `mem1-tv-cbdb` | `phase1-oz` (`1a253fbc...`)* | `gx2-mem1-tv-cbdb.enable` | `0.3680` | `Horizon GX2 MEM1: mode=tv_cbdb result=active foreground=1 tv_color=mem1 tv_depth=mem1 drc_color=mem2 drc_depth=mem2 align=2048 mem1_free_after=4112364` |
| `grouped-opaque` | `phase1-oz` (`1a253fbc...`)* | `gx2-grouped-opaque.enable`, `gx2-opaque-backcull.enable` | `0.3675` | `grouped=1 opaque_shader=1 db_shader_control=0x00000010 opaque_backcull=1` |
| `visgraph-cull` | `phase1-oz` (`1a253fbc...`)* | `gx2-visgraph-cull.enable` | `0.6234` | `mode=connectivity_only sees_camera=0`, `candidates=1363 kept=517 culled=846 fallback=0` |
| `tiled-atlas` | `phase1-oz` (`1a253fbc...`)* | `gx2-tiled-atlas.enable` | `0.5900` | `mode=1d_thin1 width=2046 height=2772 pitch=2048 mip_levels=1 image_bytes=22740992 alloc_bytes=22741488`, live patch `rects=1 spans=9` |
| `flush-pin-observe` | `phase1-oz` (`42ee66a9...`) | `gx2-world-setup-flush.enable`, `gx2-tv-post-submit-flush.enable`, `gx2-core-pin.enable`, `gx2-worker-observe.enable` | `0.3677` | Both flushes active, `main=core1 server=core0 workers=cores0+2`, 21 `worker observe` rows (0 Core 1 visits), 32 `worker schedule` rows (`allowed_mask=5`/`1`) |
| `forward-stream` | `phase1-oz` (`42ee66a9...`) | `gx2-forward-stream.enable` | `0.3615` | `forward-cone ... enabled` receipts for `streaming`, `remote_chunks`, and `lan_hub` |
| `opt2-smoke` | `phase1-opt2` (`d4b0b030...`) | *(none)* | `0.6195` | 0 Phase 1 switches active; clean dual-output + heap recovery |

*\*Note: `mem1-tv-cbdb`, `grouped-opaque`, `visgraph-cull`, and `tiled-atlas` were qualified on the pre-telemetry-fix `phase1-oz` RPX (`1a253fbc...`), whose A1–A4 / B1–B4 GPU/terrain implementation is identical to `42ee66a9...`.*
