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

## Physical Wii U Qualification (Waves 1–3)

All physical runs below were captured on retail Wii U hardware with fixed 75% world scale (`1440x809` TV + `641x360` GamePad, `surface_bytes=11378688`), RD 6, SD 5, `inactivityFpsLimit:"minimized"`, `preset:full_performance`, `dynamicResolution:false`, ~20 TPS, `gx2-profile.enable=4`, and `gx2-screen-overlays.enable=1` (`omitted_passes=0x0` unless noted). GX2 timestamp intervals (`27 MHz` top-to-bottom intervals) are **not** pure GPU busy time.

| Run | Arm / Markers | Window | Pairs | Rate (paired/s) | Median Frame | TPS | Sec | `omitted_passes` | Playing Rollover | GX2 Interval (TV / DRC / Total) |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `w1-t1-stock-control` | Stock (`phase1-oz`) | `42.634 s` | `645` | `15.129` | `59.98 ms` | `19.937` | `215` | `0x0` | `0` | `27.807 / 11.845 / 40.161 ms` |
| `w1-t4-grouped-opaque-only` | `grouped_opaque` | `56.760 s` | `1,145` | `20.173` (`+33.34%` vs `w1-t1`) | `43.67 ms` | `20.014` | `215` | `0x0` | `0` | `19.587 / 8.098 / 27.510 ms` |
| `w2-t5-opaque-backcull` | `grouped_opaque + opaque_backcull` *(rejected)* | `75.0 s` | — | `19.730` (`-2.20%` vs `w1-t4`) | — | — | `215` | `0x0` | `0` | `— / — / 27.098 ms` |
| `w2-t6-tiled-atlas` | `grouped_opaque + tiled_atlas` *(rolled over)* | `115.2 s` | `2,798` | `24.327` (`+20.59%` vs `w1-t4`) | `34.99 ms` | — | `215` | `0x0` | `true` (`3,100` overwritten) | `17.110 / 7.602 / 24.648 ms` |
| `w2-t7-visgraph-cull` | `grouped_opaque + visgraph_cull` *(visually verified)* | `58.5 s` | — | `21.690` (`+7.52%` vs `w1-t4`) | — | — | `136` | `0x0` | `0` | — |
| `w2-t8-explicit-flushes` | `grouped_opaque + world_setup_flush + tv_post_submit_flush` | `62.8 s` | — | `22.825` (`+13.15%` vs `w1-t4`) | — | — | `210` | `0x0` | `0` | `16.597 / 7.831 / 24.523 ms` |
| `w2-t9-cpu-affinity` | `grouped_opaque + core_pin` | `64.8 s` | — | `21.405` (`+6.11%` vs `w1-t4`) | — | — | `210` | `0x0` | `0` | — |
| **`w2-t10-combined-winners`** | `grouped_opaque + tiled_atlas + visgraph_cull + flushes + core_pin` **(Provisional Baseline)** | `80.748 s` | `1,928` | **`23.877`** (`+57.82%` vs `w1-t1`) | **`34.00 ms`** | `20.000` | `146` | `0x0` | `0` | `16.541 / 6.513 / 22.922 ms` |
| `w3-r1-stock-60s` | Stock (`>= 60 s` repeat) | `77.103 s` | `1,170` | `15.174` | `60.555 ms` | `19.999` | `210` | `0x0` | `0` | `28.632 / 12.121 / 40.812 ms` |
| `w3-r2-grouped-60s` | `grouped_opaque` (`>= 60 s` repeat) | `60.772 s` | `1,217` | `20.026` (`+31.98%` vs `w3-r1`) | `-16.24 ms` vs `w3-r1` | `19.993` | `210` | `0x0` | `0` | `-13.637 ms` vs `w3-r1` |
| `w3-r3-tiled-atlas-60s` | `grouped_opaque + tiled_atlas` (`>= 60 s` repeat) | `60.868 s` | `1,400` | `23.001` (`+14.86%` vs `w3-r2`, `+51.58%` vs `w3-r1`) | `36.755 ms` (`p95=64.285`, `p99=70.775`) | `20.010` | `210` | `0x0` | `0` | `17.893 / 7.349 / 25.425 ms` |

### Provisional Performance Baseline & Reconciliations

- **Provisional Performance Baseline:** `w2-t10-combined-winners` (**`23.877` paired/s**, `34.00 ms` median frame, `20.000 TPS`, `redraw 9.047 ms + submit 9.836 ms + gx2_wait 20.909 ms`, `0` playing rollover, `0x0` omitted passes). In clean `>= 60 s` non-rolling `210`-section runs, `w3-r3-tiled-atlas-60s` measured `23.001` paired/s (`36.755 ms` median), confirming `w2-t10-combined-winners` outperforms `grouped_opaque + tiled_atlas` alone; the earlier `24.327` paired/s in `w2-t6-tiled-atlas` came from a rolled-over `115.2 s` / `215`-section run.
- **Test 10 Cohort Reconciliation:** All `3,210` retained HZP `playing` frames span `134.31 s` (including the pre-settle streaming ramp), whereas the settled `146`-section `gx2_physical_report` cohort (`first_window_end_ms=73105`, `last_window_end_ms=151852`, window-end span `78.747 s`, true elapsed window duration `80.748 s` including the initial ~2 s window) comprises `1,928` paired submissions (`23.877` paired/s).
- **Preserved Unsuccessful / Deferred Physical Evidence:**
  - `w1-t2-mem1-tv-cbdb`: `Horizon GX2 MEM1: mode=tv_cbdb result=unverified_arena foreground=1 tv_color=mem2 tv_depth=mem2` — `display_mem1()` (`world_scale.c:190`) requires `MEMFindContainHeap(display[0]->image)->tag == MEM_EXPANDED_HEAP_TAG && MEMGetArena(heap) == MEM_BASE_HEAP_MEM1` across all 4 WHB buffers, which returned `NULL` on real Cafe OS.
  - `w1-t3-opt2-160-2200`: `phase1-opt2` failed Cafe OS launch (`CODE: 1602200`, `Process: 15`, `Internal Code: -470084`, `Function ZLIB_UncompressFromStream, Line:415`).
  - `w2-t5-opaque-backcull`: `-2.20%` vs `w1-t4-grouped-opaque-only`; excluded from combined winners.
- **Standalone Re-Z Diagnostic (`w3-r4-rez-diagnostic`, `HorizonReZ.wuhb` SHA-256 `52efdf7eb2eba85c07475ed207c0e769f8b062e212120b33ade8e6f14a3f46bf`):**
  - `GX2 ReZ parity stage result=PASS`, `GX2 ReZ timing complete=1`, `GX2 ReZ fixture result=PASS` (`28` repeated controls, `48` paired 27 MHz bottom-counter samples, wrong-KILL control `diff=97682` TV / `17542` GamePad).
  - Paired Re-Z GPU interval deltas vs stock (`reduce.py`): TV (`1920x1080`) `-10.3%` (`far=0`), `-38.4%` (`far=8, order=0`), `-25.3%` (`far=8, order=1`), `-42.6%` (`far=24, order=0`), `-28.4%` (`far=24, order=1`); GamePad (`854x480`) `-9.8%` / `-9.7%` (`far=0`), `-39.0%` (`far=8, order=0`), `-25.6%` (`far=8, order=1`), `-42.9%` (`far=24, order=0`), `-28.5%` (`far=24, order=1`).

## Phase 2 Engineering Handoff

1. **MEM1 allocator ownership & scaled render-target placement** (without bypassing ownership validation).
2. **Native loader / decompression failure (`160-2200` / `ZLIB_UncompressFromStream`)** & narrower speed-oriented compiler optimisation.
3. **Safe CPU/GPU pipelining** (`redraw + submit` `18.88 ms` vs `gx2_wait` `20.91 ms` in `w2-t10-combined-winners` are now balanced) and **Re-Z terrain shader integration** backed by `w3-r4-rez-diagnostic`.
4. **Frame-time spikes & streaming contention** (`w3-r3` `p95=64.285 ms`, `max_gap=129.28 ms`) and further geometry/depth/shader optimisation.
