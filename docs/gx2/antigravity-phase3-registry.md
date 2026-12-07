# Antigravity Phase 3 Native Performance Task Registry

- **Repo branch**: `antigravity/native-performance-phase3` (branched from `antigravity/native-performance-phase2` @ `9cc1e9aa23cce4ddcc9e71baf3ab45b47656e5b2`)
- **Worktree**: `C:\dev\personal\MCHorizonWiiU-antigravity`
- **WSL Native Source**: `/var/tmp/antigravity-phase3-20261206/source` (reconstructed cleanly from `d10f35b` via `tools/apply_antigravity_patches.sh`, verified zero diff after Phase 1 + Phase 2 and after Phase 3 patches `01`..`05`)
- **Toolchain**: Cafe 1.1.1 (`/var/tmp/mchorizon-rc70-toolchain-1.1.1/environment.sh`)
- **Artifacts**: `C:\dev\personal\MCHorizonWiiU-artifacts\antigravity-phase3-20261206\`

## Preserved Remote Branch Identities (`origin`)

| Branch | Verified Remote Commit (`origin`) | Notes |
|---|---|---|
| `main` | `2d420f904776b1b7cfc732a15dab47fd6f9abb29` | Canonical baseline (untouched) |
| `antigravity/native-performance-phase1` | `aa2dcbcfb88f5db943f3f15dca02ce1efe7e7e93` | Phase 1 checkpoint (`23.877` paired/s + `HorizonReZ`) |
| `antigravity/native-performance-phase2` | `9cc1e9aa23cce4ddcc9e71baf3ab45b47656e5b2` | Phase 2 checkpoint (`48.188` paired/s `P2-T7`, handover `96511759d`, plus `04` patch duplicate-hunk fix `9cc1e9aa2`) |
| `antigravity/native-performance-phase3` | *(active)* | Phase 3 development branch (`60 FPS` & beyond) |

## Phase 3 Implementation Commits & Portable Patches

| Commit | Summary | Portable Artifact(s) | Host / PPC Verification |
|---|---|---|---|
| `2950e90cf` | Initialize Phase 3 registry & record remote preservation | `docs/gx2/antigravity-phase3-registry.md` | `check_public_tree.py` PASS |
| `3c971923c` | Calibrate code-heap auditor against `phase2-oz` & `phase2-opt2` `usb_mic` failure | `tools/phase2_code_heap_audit.py`, `tools/test_phase2_code_heap_audit.py` | `5/5` Python unittest OK; `build-oz` rc=0, `build-opt2` rc=2 |
| `bbd807567` | Add Phase 3 narrow `opt-level=2` Cargo profile candidates | `patches/antigravity-phase3/01-cargo-phase3-leaf-terrain-math-opt2-profile.toml`, `02-cargo-phase3-render-host-opt2-profile.toml` | Verified per-crate `nm` deltas & PPC `objdump` |
| `e19372701` | Add 16.7ms/33.4ms frame buckets & 28ms slow-window spike attribution | `tools/phase2_spike_analyze.py`, `tools/test_phase2_spike_analyze.py` | `2/2` Python unittest OK; `P2-T7` `4,622` frames analyzed |
| `d0600aac5` | Protect `INTEGRATED_TICK` & `REGION_WRITE` under `worker-nice` | `patches/antigravity-phase3/01-worker-nice-protect-server-and-save.patch`, `wiiu/diagnostics/worker-schedule-test/` | `45/45` host C checks PASS; `worker_schedule.c` PPC `-Werror` OK |
| `83b624c7f` | Add conservative VisGraph visibility regression fixtures | `patches/antigravity-phase3/02-visgraph-conservative-tests.patch`, `wiiu/diagnostics/visgraph-conservative-probe/` | `29/29` Rust host tests PASS (3 ignored) |
| `7b88e1000` | Add guarded both-output MEM1 `all_cbdb` & overlap `defer-flip` switches | `patches/antigravity-phase3/03-mem1-all-cbdb-and-overlap-defer-flip.patch`, `wiiu/diagnostics/gx2-mem1-probe/{host_test.c,host_tests.rs}` | `8/8` C + `6/6` Rust tests PASS; PPC `-Werror` OK |
| `55cd3b028` | Add guarded same-view grouped solid draw cache | `patches/antigravity-phase3/04-grouped-solid-cache-and-lib-hooks.patch` | `3/3` Rust unit tests PASS |
| `56858e194` | Dead-code-eliminate unreachable dedicated server on Wii U | `patches/antigravity-phase3/05-cafe-dce-dedicated-server.patch` | Native LTO build verified (`-293.5 KiB` `.text` in `phase3-oz`) |

## Native Packages & Recalibrated Code-Heap Audit (`phase2_code_heap_audit.py`)

Both packages built with Cafe `1.1.1` and verified by `@verifier`:

| Build | Profile | `HorizonWiiU.rpx` Size & SHA-256 | `HorizonWiiU.wuhb` Size & SHA-256 | Expanded `.text` | Delta Footprint vs `phase2-oz` | Conservative Physical Headroom | `usb_mic` Margin | Gate |
|---|---|---|---|---:|---:|---:|---:|---|
| **`phase3-oz`** | Workspace `-Oz` + Cafe DCE | `37,716,966 B` (`5542960fce2bc4fe7d0f4383637183169fa96ff549f1af112a08c91c467f4adf`) | `37,717,788 B` (`bd7e6db61a660c7520710f5241fbe07c40f39b0c28b37ab0329068bc9ff5806b`) | `46,713,084 B` | `-352,256 B` | **`+344.00 KiB`** | `+789,376 B` | **PASS** |
| **`phase3-opt2`** | `02-cargo-phase3-render-host-opt2-profile.toml` (`glam`, `horizon-terrain-data`, `horizon-wiiu-gx2-terrain`, `horizon-wiiu-loading-host` @ `opt-level=2`) + Cafe DCE | `37,784,091 B` (`b5640b698bf6240f72c4d808b776e7deaf54d4ce54cd637092e2f2da145f63ef`) | `37,784,908 B` (`04afb327c20339b1cfba81b2a73b1ffb1252fb8718eae7f259cbeff44b7dd74f`) | `46,839,780 B` | `-220,544 B` | **`+215.38 KiB`** | `+657,664 B` | **PASS** |

## Cemu Village Qualification (`Cemu-v2.6-rc70-4d0a4885.exe`, `--cpu-mode multi`, Fixed 75%, RD 6, SD 5)

All arms ran with `gx2-profile.enable=4`, `gx2-screen-overlays.enable`, and `BASE + Re-Z + Overlap` (`gx2_benchmark_report.py` disambiguates pre-flight windows via `VILLAGE_TRACE` serial range):

| Arm | Build | Extra Markers | In-Game Receipts & Steady-State Passes | Save & Bulk Heap | Harness Exit & PNGs |
|---|---|---|---|---|---|
| **`p3-oz-control`** | `phase3-oz` | `gx2-mem1-tv-cbdb.enable` | Steady `omitted_passes=0x0`, `MEM1=tv_cbdb active`, `ReZ=active`, `frame overlap active=1 defer_flip=0` | `save_barrier_ok=true`, `bulk_free=234880920` | **FULL PASS** (`rc=0`, `coreinit.exit(0)`, distinct `1920x1080` TV + `854x480` DRC PNGs) |
| **`p3-opt2-control`** | `phase3-opt2` | `gx2-mem1-tv-cbdb.enable` | `556/556` steady `omitted_passes=0x0`, `MEM1=tv_cbdb active`, `ReZ=active`, `frame overlap active=1 defer_flip=0` | `save_barrier_ok=true`, `bulk_free=234880920` | **FULL PASS** (`rc=0`, `coreinit.exit(0)`, distinct `1920x1080` TV + `854x480` DRC PNGs) |
| **`p3-mem1-all-cbdb`** | `phase3-oz` | `gx2-mem1-all-cbdb.enable` | Steady `omitted_passes=0x0`, `MEM1: mode=all_cbdb result=active tv_color=mem1 tv_depth=mem1 drc_color=mem1 drc_depth=mem1 mem1_free_before=13516780 mem1_free_after=2129900`, `retired_and_freed slots=0xf bytes=11378688 mem1_free_after=13516780` | `save_barrier_ok=true`, `bulk_free=234880920` | **FULL PASS** (`rc=0`, `coreinit.exit(0)`, TV & DRC PNGs bit-identical to `p3-oz-control`) |
| **`p3-overlap-defer-flip`** | `phase3-oz` | `gx2-mem1-tv-cbdb.enable`, `gx2-overlap-defer-flip.enable` | Steady `omitted_passes=0x0`, `frame overlap: active=1 grouped=0 defer_flip=1 fallback_drains=0` | `save_barrier_ok=true`, `bulk_free=234880920` | **FULL PASS** (`rc=0`, `coreinit.exit(0)`, TV & DRC PNGs bit-identical to `p3-oz-control`) |
| **`p3-grouped-solid-cache`** | `phase3-oz` | `gx2-mem1-tv-cbdb.enable`, `gx2-grouped-solid-cache.enable` | `564/564` steady `omitted_passes=0x0`, `grouped solid cache active target=0` & `target=1` | `save_barrier_ok=true`, `bulk_free=234880920` | **FULL PASS** (`rc=0`, `coreinit.exit(0)`, TV & DRC PNGs bit-identical to `p3-oz-control`) |
| **`p3-worker-nice`** *(independent)* | `phase3-oz` | `gx2-mem1-tv-cbdb.enable`, `gx2-worker-nice.enable` | `omitted_passes=0x0`, `protected={main,integrated-tick,region-write} demoted={stream,mesh,proto-save,chunk-decode}` | Reached `92/90` columns at `562.5 s` | Hit `gx2_cemu_village.py` `650 s` cold-spawn timeout twice under Cemu software scheduler (note: `p3-worker-nice-defer-flip` previously completed spawn in `539.6 s`, save barrier, and `bulk_free=234880920`) |

## Timing-Accounting Limitation (`invalid_game_steps = 1,267` in `P2-T7`)

- **Root cause (`crates/horizon-client/src/platform/cafe.rs:1280` + `cafe_performance.rs:206`)**: `StepSpans` passes `redraw.saturating_sub(work.terrain_animation_work)` while `WallTimes::observe()` rejects any step where `work.submission > spans.redraw` (incrementing `invalid_steps` and dumping the entire step duration into `other_inside_game_step`).
- **Interpretation rule**: `Horizon Cafe CPU per frame:` (`redraw_ms=9.686`, `submit_ms=4.707`, `gx2_wait_ms=5.432` in `P2-T7`) and `HZP` per-frame stage timings are **unaffected** by `invalid_steps`. Only `Horizon Cafe wall game:` (`other_ms`) and `Horizon Cafe wall render:` (`redraw_ms`, `submit_ms`, `gx2_wait_ms`) under-report on invalid steps.
- **Cohort distinction**: Keep the complete `4,622`-record `playing` HZP ring (`P50=17.13 ms`, `P95=48.99 ms`, `P99=74.83 ms`, `Max=609.34 ms`) distinct from the `72.321 s` / `3,485`-pair settled stationary `P2-T7` benchmark cohort (`48.188` paired/s, `P50=16.89 ms`, `P95=34.18 ms`, `P99=39.03 ms`).

## Minimal Supervised Physical Wii U Test Matrix (`COM7`, Fixed 75%, RD 6, SD 5, DRS Off, `>= 60 s` Settled)

Preserve `G:\wiiu\apps\HorizonWiiU\HorizonWiiU.wuhb.rc70-pre-quad-20261204` (`b97e7de1...`) and `phase2-oz` (`26fd6736...`). Keep `gx2-profile.enable=4`, `gx2-screen-overlays.enable`, Minimized-only inactivity limiting, and `P2-T7` base markers (`BASE + gx2-rez-terrain.enable + gx2-frame-overlap.enable`):

1. **`P3-T1` (`phase3-oz` + `P2-T7` Control)**: Verify physical parity with `P2-T7` (`~48.19` paired/s, `~20.0 TPS`).
2. **`P3-T2` (`phase3-oz` + `P2-T7` + `gx2-worker-nice.enable`)**: Verify `protected={main,integrated-tick,region-write}`, `TPS >= 19.9` (zero `9-13 TPS` starvation dips), and P95/P99 reduction.
3. **`P3-T3` (`phase3-opt2` + `P2-T7` without `worker-nice`)**: Verify physical boot past `160-2200` (`+215.38 KiB` below `phase2-oz` ceiling) and isolated `opt-level=2` `redraw`/`submit` CPU speedup.
4. **`P3-T4` (`phase3-oz` + `P2-T7` swapping `tv-cbdb` -> `gx2-mem1-all-cbdb.enable`)**: Verify `mode=all_cbdb result=active`, `retired_and_freed`, and DRC GPU span reduction.
5. **`P3-T5` (`phase3-oz` + `P2-T7` + `gx2-overlap-defer-flip.enable`)**: Verify `defer_flip=1` receipt and `wait_flip_ms` reduction without extra `forced_drains`.
6. **`P3-T6` (`phase3-oz` + `P2-T7` + `gx2-grouped-solid-cache.enable`)**: **Major Winner** — `grouped solid cache active target=0,1`, `30.650` paired/s full / **`33.084` paired/s** settled (`submit_ms` cut `-47.6%` to `5.001 ms`), `20.005 TPS` settled, `0x0` omitted passes, `MEM1 release retired=43221/43221`, `bulk_free=234880920`.
7. **`P3-T7` (`phase3-opt2` + `P2-T7` + `worker-nice` + `all-cbdb` + `overlap-defer-flip` + `grouped-solid-cache`)**: **Phase 3 Combined Winner (New Peak)** — **`49.349` paired/s** full (`112.445 s`, `5,549` pairs) / **`54.044` paired/s** settled (`>= 60 s`: `74.217 s`, `4,011` pairs, `P50 = 16.98 ms`, `P95 = 26.71 ms`, `P99 = 28.85 ms`, **`20.036 TPS`**, `submit = 2.510 ms`, `redraw = 10.045 ms`, `gx2_wait = 6.204 ms`, **GPU `8.954 / 2.661 / 11.615 ms`**, `<= 16.7 ms = 34.0%`, `isolated_spikes = 3`, `0x0` settled omitted passes, `MEM1 release retired=44544/44544`, `save_barrier_ok`, `bulk_free=234880920`). Exceeded `P2-T7` (`48.188`), though sustained `60.0 FPS` (`<= 16.67 ms` avg & tight tails) still requires cutting the remaining `redraw` (`10.045 ms`) and `gx2_wait` (`6.204 ms`) plus traversal/heavy-scene/unique-scanout qualification.
   - **A/B/A Control Regression Investigation (`phase2-oz` -> `phase3-oz` -> `phase2-oz`)**: **Zero source/build regression in `phase3-oz`**. Arm A (`phase2-oz`): `44.053` paired/s settled (`66.375 s`); Arm B (`phase3-oz`): **`48.453` paired/s** settled (`74.298 s`, `0.00 ms` `terrain_wait`, `3,840` overlapped frames); Arm A repeat (`phase2-oz`): `43.923` paired/s settled (`98.492 s`). `P3-T1`–`P3-T6` dropped to `26–33` paired/s because `overlap_blocked_by_screen` (`!frame.screen.is_empty()` during night/dusk vignette) disabled `frame_overlap_active`, turning on `per_output_terrain_waits = true` (`9.48–9.88 ms` synchronous `GX2DrawDone()` inside `submit_drc`).
   - **`P3-T7` Repeat Confirmation (`P3-T7-R`)**: Confirmed **`52.399` paired/s** settled (`62.177 s`, `3,258` pairs, `P50 = 16.89 ms`, `P95 = 26.15 ms`, `P99 = 27.65 ms`, `20.040 TPS`, `submit = 2.413 ms`, `redraw = 10.882 ms`, `gx2_wait = 6.414 ms`, GPU `8.816 / 2.824 / 11.640 ms`, `<= 16.7 ms = 32.2%`, `isolated_spikes = 3`, `3,720` overlapped frames, `0` playing records lost in `8,465` total HZP).
   - **`P3-T8` Screen-Effects Overlap Fix (`06-overlap-screen-effects.patch`, `phase3-opt2-ose` `2d24f566...`)**: Resolved `overlap_blocked_by_screen` behind `gx2-overlap-screen-effects.enable` (`5/5` Rust unit tests PASS; Cemu Village FULL PASS with `8,760` overlapped frames & `scaled screen effects submitted on both outputs`). Physically achieved **`52.645` paired/s** across full gameplay (`130.383 s`, `6,864` pairs) and **`52.820` paired/s** settled (`90.289 s`, `4,769` pairs, **`P50 = 16.74 ms`**, `P95 = 25.57 ms`, `P99 = 29.36 ms`, **`20.003 TPS`**, **`submit = 1.552 ms`**, `redraw = 11.989 ms`, `gx2_wait = 7.668 ms`, GPU `11.132 / 2.846 / 13.977 ms`, **`0x0` omitted passes across all `65` windows**, `6,720` overlapped frames, `0` fallback/forced drains, `MEM1 release retired=49322/49322`, `save_barrier_ok`, `bulk_free=234880920`).
   - **Open Before Phase 4**: `worker-nice` cold/warm/traversal loading check, targeted `all-cbdb` / `defer-flip` ablation on `P3-T8`, broader heavy-scene/traversal & unique-scanout verification, and closing the remaining `~2.1 ms` (`redraw=11.989 ms`, `gx2_wait=7.668 ms`) to sustained `>= 60.0 FPS`. Upstream compatibility recorded in [upstream-maintenance.md](upstream-maintenance.md).
