# Antigravity Phase 2 Native Performance Task Registry

- **Repo branch**: `antigravity/native-performance-phase2` (branched from `antigravity/native-performance-phase1` at `aa2dcbc`)
- **Base Phase 1 registry**: [antigravity-phase1-registry.md](antigravity-phase1-registry.md)
- **Worktree**: `C:\dev\personal\MCHorizonWiiU-antigravity`
- **WSL Native Source**: `/var/tmp/antigravity-phase2-20261205/source` (isolated copy of `/var/tmp/antigravity-phase1-20261204/source`)
- **Toolchain**: Cafe 1.1.1 (`/var/tmp/mchorizon-rc70-toolchain-1.1.1/environment.sh`)
- **Artifacts**: `C:\dev\personal\MCHorizonWiiU-artifacts\antigravity-phase2-20261205\`

## Provisional Phase 1 Baseline & Re-Z Checkpoint

- **Provisional Baseline (`w2-t10-combined-winners`)**: `23.877` paired/s over `80.748 s` (`34.00 ms` median, `59.15 ms` P95, `~41.88 ms` average frame interval, `41.48 ms` game loop, `20.91 ms` explicit GX2 waits, `20.57 ms` non-wait game-loop wall time, `16.541 ms` TV / `6.513 ms` GamePad / `22.922 ms` combined GPU timestamp intervals, `20.000 TPS`, `234,880,920 B` bulk-heap recovery, `0` playing rollover, `0x0` omitted passes).
- **Standalone Re-Z Diagnostic (`w3-r4-rez-diagnostic`, `HorizonReZ.wuhb` SHA-256 `52efdf7eb2eba85c07475ed207c0e769f8b062e212120b33ade8e6f14a3f46bf`)**: Physical parity PASS (`28` controls), `timing_complete=1` (`48` paired 27 MHz samples), `GX2 ReZ fixture result=PASS`, `10%–43%` paired GPU interval reduction across `0/8/24` far-draw overdraw workloads.

## Bounded Pre-Physical Correctness Audit

1. **Custom-pack `terrain_animation.update()` overlap drain (`wiiu/loading_host/lib.rs:2517-2527`)**: Added `unsafe { horizon_loading_host_drain_overlap() };` immediately before `self.terrain_animation.update(...)` when `self.resident_animations` is `None`.
2. **`app_released` & flanking `PROCUI_CALLBACK_RELEASE` retirement (`wiiu/loading_app/main.c`, `wiiu/loading_host/loading_host.{c,h}`)**: `app_released()` now calls `horizon_loading_host_drain_overlap()` before `horizon_gx2_world_scale_foreground_released()`, and `horizon_loading_host_register_foreground_callbacks()` registers idempotent flanking `PROCUI_CALLBACK_RELEASE` callbacks at priorities `150` and `50` around `WHBGfx`'s `100`. `overlap_retire_internal()` skips redundant `GX2Flush()`/`GX2DrawDone()` when `force_draw_done` observes `retired >= submitted >= target > 0`.
3. **Phase 1 CPU-only prep audit (`wiiu/loading_host/lib.rs:3114-3147`)**:
   - `crumbling.prepare()` and `models.prepare_hand()` / `models.prepare_world()` clear/fill CPU `Vec`s only; GPU uploads occur strictly in `draw_target` after Phase 2 retirement.
   - `stock_lightmap_pixels()` produces a CPU buffer; `horizon_gx2_terrain_lightmap()` runs strictly in Phase 3 after Phase 2 retirement.
   - `upload_section()` allocates *new* immutable `GX2RBuffer`s (`terrain_section_create`); replaced or evicted sections are pushed onto `self.retired_terrain` via `retire_section()` and only freed after `flush_retired()` (which calls `horizon_loading_host_drain_overlap()` when pending) or `finish_retired_after_wait()` (which runs in Phase 3 after Phase 2 retirement). Zero in-flight GPU buffers are mutated or freed in Phase 1.
4. **Timestamp semantics, fallback, & wait accounting (`loading_host.c:291-354`, `lib.rs:3153,5099`)**: `overlap_retire_internal()` waits on `max(target, current_submitted)`, verifies `waited && after_submitted >= wait_target && retired >= after_submitted`, falls back to `drain_guarded_commands_through(target)` (`GX2Flush` + `GX2DrawDone`) on failure, enforces `<= 1` frame in flight via `if (overlap_state.pending) horizon_loading_host_drain_overlap()` at `present_overlap`/`present_with_clear`/`present_grouped` entry, and adds `overlap_wait_ns` directly into `frame_work.gpu_wait`.
5. **60-FPS profiling ring capacity (`wiiu/loading_host/gx2_profile.c:22`)**: Raised `CAPACITY` from `4096` to `8192` (`+1.44 MiB` `.bss`, `0` code-heap impact, preserves `bulk_free=234880920`, retains `136.5 s` at 60 FPS / `273 s` at 30 FPS).

## Native Packages & Calibrated Code-Heap Estimates (`0x04020000`)

Calibrated against physical `w1-t3-opt2-160-2200` (`0x04020000` = `67,239,936 B` needed vs `67,096,512 B` contiguous donor heap, `6,196,032 B` omitted system RPL/loader overhead). **Treat these as estimates until physical Wii U launch succeeds.**

| Build Arm | Profile | `HorizonWiiU.rpx` SHA-256 | `HorizonWiiU.wuhb` SHA-256 | Expanded `.text` | Estimated Physical Headroom |
|---|---|---|---|---:|---:|
| **`phase2-oz`** | Workspace `-Oz` | `9f7247b49efd4c0587f1b274082f6bb0a5a6cbca36f942a7184caa3e5d9935f6` | `26fd6736ee51211ed24cb019f11e04a2f8813fa5f8c65a4f01afb613c69c9f73` | `47,009,852 B` | `6,109,056 B` (**5.826 MiB** est.) |
| **`phase2-opt2`** | Narrow `opt-level=2` (`glam`, `horizon-core`, `horizon-terrain-data`, `horizon-wiiu-gx2-terrain`, `horizon-wiiu-loading-host`, `flate2`; `horizon-client-render` at `-Oz`) | `70e040f6561787403a5a21b98166d9833b5798bcae9e8348f7f25d812e9589bb` | `91e6293c9502a1d7f30222525d2f351b2382f13439f3dbcc9401232a59ca800a` | `47,424,764 B` (`+412,432 B` archive `.text` delta) | `5,669,952 B` (**5.407 MiB** est.) |

## Cemu Complete-Pass Village Qualification (`Cemu-v2.6-rc70-4d0a4885.exe`, `--cpu-mode multi`)

All arms used fixed 75% (`1440x809` TV + `641x360` GamePad world targets), distinct `1920x1080` TV + `854x480` GamePad PNG captures, `gx2-screen-overlays.enable=1` (`omitted_passes=0x0` in steady state), `gx2-profile.enable=4`, Phase 1 combined baseline markers (`BASE`), `bulk_free=234880920` (`bulk_free_ok=true`), `save_barrier_ok=true`, and `coreinit.exit(0)`:

| Arm | Build (`HorizonWiiU.rpx`) | Extra Markers (beyond `BASE`) | Verified Key Receipts |
|---|---|---|---|
| `p2-control` | `phase2-oz` (`0342673d...`) | *(none)* | `444` steady-state `omitted_passes=0x0` records; clean baseline (Re-Z/MEM1/worker-nice paths untouched in final rebuild) |
| `p2-rez-terrain` | `phase2-oz` (`0342673d...`) | `gx2-rez-terrain.enable` | `Horizon GX2 ReZ: active=1 db_shader_control=0x00000070 eligible_draws=68 cutout_draws=68`; crisp visual parity (`terrain.c` untouched in final rebuild) |
| `p2-mem1-tv-cbdb` | `phase2-oz` (`0342673d...`) | `gx2-mem1-tv-cbdb.enable` | `Horizon GX2 MEM1 heap: verified=1 ... base_tag=0x46524d48 owner_tag=0x45585048`, `mode=tv_cbdb result=active` (`mem1_free_before=13516780 -> mem1_free_after=4112364`), `release: result=retired_and_freed draw_done=1 slots=0x3 bytes=9400320 mem1_free_after=13516780` (`world_scale.c` untouched in final rebuild) |
| `p2-opt2-narrow` | `phase2-opt2` (`e0290fac...`) | `gx2-worker-nice.enable` | `Horizon Cafe worker priority guard enabled: background_min_priority=20`; `604` `omitted_passes=0x0` records (`worker_schedule.c` untouched in final rebuild) |
| **`p2-frame-overlap-final`** | **`phase2-oz` (`9f7247b4...`)** | `gx2-frame-overlap.enable` | **`ring_capacity=8192`**, `overlapped_frames=8520 timestamp_waits=8511 fallback_drains=0 forced_drains=8` (`99.89%` `GX2WaitTimeStamp` retirements), `586` `omitted_passes=0x0` records |
| **`p2-opt2-final`** | **`phase2-opt2` (`70e040f6...`)** | *(none — `BASE` only)* | **`ring_capacity=8192`**, `436` `omitted_passes=0x0` records, clean startup & heap recovery |

## Revised Physical Wii U Test Matrix (`COM7`, Fixed 75%, RD 6, SD 5, DRS Off, `>= 60 s` Settled)

Preserve `G:\wiiu\apps\HorizonWiiU\HorizonWiiU.wuhb.rc70-pre-quad-20261204` (`b97e7de1...`), keep `gx2-profile.enable=4` + `gx2-screen-overlays.enable=1` (`omitted_passes=0x0`), Minimized-only inactivity limiting, and `BASE` (`gx2-grouped-opaque.enable`, `gx2-tiled-atlas.enable`, `gx2-visgraph-cull.enable`, `gx2-world-setup-flush.enable`, `gx2-tv-post-submit-flush.enable`, `gx2-core-pin.enable`):

1. **P2-T1 (`phase2-oz` Control):** `BASE` markers -> verify parity with Phase 1 `w2-t10-combined-winners` (`~23.88` paired/s).
2. **P2-T2 (`phase2-oz` + Re-Z):** `BASE + gx2-rez-terrain.enable` -> verify `Horizon GX2 ReZ: active=1 db_shader_control=0x00000070`, visual parity, GPU intervals, and whole-frame `paired/s`.
3. **P2-T3 (`phase2-oz` + Frame Overlap):** `BASE + gx2-frame-overlap.enable` -> verify `timestamp_waits >> forced_drains`, `overlap_wait_ns`, whole-frame `paired/s`, and save/HOME/foreground-release lifecycle.
4. **P2-T4 (`phase2-oz` + Physical MEM1):** `BASE + gx2-mem1-tv-cbdb.enable` -> verify `Horizon GX2 MEM1: mode=tv_cbdb result=active` (actual MEM1 placement, NOT MEM2 fallback), `retired_and_freed`, and `paired/s`.
5. **P2-T5 (`phase2-opt2` without `worker-nice`):** `BASE` on `phase2-opt2` (`91e6293c...`) -> verify physical boot past `160-2200` and isolated `opt-level=2` CPU/frame-time effect.
6. **P2-T6 (`phase2-oz` + Worker Nice):** `BASE + gx2-worker-nice.enable` on `phase2-oz` (`26fd6736...`) -> verify `p95`/spike effect and confirm no regression in terrain readiness, Village traversal, or simulation.
7. **P2-T7 (Combined Verified Winners):** Combine only individually verified physical improvements on `phase2-opt2` (if P2-T5 boots and helps) or `phase2-oz`.

## Physical Wii U Qualification Results (`P2-T1` – `P2-T7`)

All gameplay arms measured on settled `146`-section Village terrain at fixed `75%` (`1440x809` TV + `641x360` GamePad, `11,378,688 B`), RD 6, SD 5, DRS off, `omitted_passes=0x0`, `gx2-profile.enable=4` (`CAPACITY=8192`), `0` playing-ring rollover, `save_barrier_ok=true`, and `bulk_free=234,880,920 B` full recovery:

| Arm | Build & Markers | Settled Window | Paired/s (ms/pair) | Median / P95 / P99 (ms) | GX2 27 MHz Span TV / DRC / Total (ms) | TPS | Outcome |
|---|---|---|---:|---:|---:|---:|---|
| **P2-T1** | `phase2-oz` + `BASE` | `64.701 s` (`1,556` pairs) | **24.049** (`41.582`) | `34.09 / 60.14 / 66.57` | `16.912 / 6.145 / 22.786` | `20.000` | Baseline parity |
| **P2-T2** | `phase2-oz` + `BASE + Re-Z` | `98.610 s` (`2,595` pairs) | **26.316** (`38.000`, **+9.4%**) | `33.53 / 54.10 / 57.60` | `15.107 / 6.108 / 20.866` | `20.008` | **PASS (Winner)** |
| **P2-T3** | `phase2-oz` + `BASE + Overlap` | `62.465 s` (`1,818` pairs) | **29.104** (`34.359`, **+21.0%**) | `33.40 / 41.79 / 43.90` | `15.110 / 4.113 / 19.583` | `19.899` | **PASS (Winner)** |
| **P2-T4** | `phase2-oz` + `BASE + MEM1` | `80.512 s` (`2,056` pairs) | **25.537** (`39.159`, **+6.2%**) | `33.76 / 52.21 / 55.11` | `11.360 / 6.363 / 17.095` | `19.997` | **PASS (Winner)** |
| **P2-T5** | `phase2-opt2` + `BASE` | — | — | — | — | — | **FAIL (`160-2200` / `-470084`, `0x04020000` needed vs `64 MiB` heap)** |
| **P2-T6** | `phase2-oz` + `BASE + Worker Nice` | `76.349 s` (`2,278` pairs) | `29.837` (`33.516`) | `33.41 / 35.62 / 37.32` | `14.389 / 6.472 / 20.787` | **`17.237`** | **REJECTED (`9.38 TPS` dips; server thread demoted to prio 20)** |
| **P2-T7** | `phase2-oz` + `BASE + Re-Z + Overlap + MEM1` | `72.321 s` (`3,485` pairs) | **48.188** (`20.752`, **+100.4%**) | **`16.89 / 34.18 / 39.03`** | **`8.259 / 3.773 / 11.997`** | **`19.994`** | **PASS (Combined Checkpoint)** |

### Key Receipts & Findings
- **P2-T3 (`Frame Overlap`)**: `overlapped_frames=2160 timestamp_waits=2159 fallback_drains=0 forced_drains=0`, `gx2_wait_ms` reduced from `20.81 ms` to `10.73 ms` (`3.9–5.0 ms` late), clean `HOME`/foreground release.
- **P2-T4 (`MEM1`)**: `Horizon GX2 MEM1: mode=tv_cbdb result=active tv_color=mem1 tv_depth=mem1 mem1_free_before=13516780 mem1_free_after=4112364`, `release: result=retired_and_freed submitted=46227 retired=46227 bytes=9400320 mem1_free_after=13516780`, TV GPU span `-32.8%`.
- **P2-T5 (`phase2-opt2`)**: `LiCacheLineCorrectAlloc(32772) failed`, `used 482:67065536, free 1:30976`, `needed code heap is (0x04020000)` (~`128 KiB` over the `64 MiB` `max_codesize` ceiling).
- **P2-T6 (`worker-nice`)**: `worker_schedule.c` `apply_priority_if_enabled` exempted `HORIZON_SCHEDULE_ROLE_MAIN` but not `HORIZON_SCHEDULE_ROLE_INTEGRATED_TICK`, demoting the Core 0 server thread to priority `20` and starving TPS to `17.237`.
- **P2-T7 (`Combined Winners`)**: `ReZ active=1 eligible_draws=222 cutout_draws=222`, `MEM1 mode=tv_cbdb result=active` + `retired_and_freed` (`40082/40082`), `overlapped_frames=3720 timestamp_waits=3719 fallback_drains=0 forced_drains=0`, `gx2_wait_ms` avg `5.432 ms`, `7,928 / 8,192` HZP frames retained (`4,622` playing frames, `0` overwritten). Sustained **`48.188` paired/s** (`+100.4%` vs `P2-T1`, **`16.89 ms`** median pacing, **`19.994 TPS`**), surpassing the 30 FPS and 40 FPS milestones cleanly.
