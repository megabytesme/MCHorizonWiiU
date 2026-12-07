# Wii U Native Performance Roadmap (Phase 3+)

Based on the verified Phase 3 combined checkpoint (`P3-T7`: **54.044 paired/s** settled, **18.503 ms/pair**, **16.98 ms median**, **26.71 ms P95**, **28.85 ms P99**, **20.036 TPS**, **0x0 omitted passes**; confirmed by `P3-T7-R` at **52.399 paired/s** settled) and the Phase 2 baseline (`P2-T7`: **48.188 paired/s**).

> [!IMPORTANT]
> The original objective — **sustained physical 60 FPS (`<= 16.67 ms`) and beyond**, with independent TV + GamePad outputs, stock Full Performance graphics, `~20 TPS`, and complete world/streaming integrity — **remains active and unmet**.
>
> In the current settled `146`-section scene, closing the gap from `18.503–18.932 ms` average (`52.820–54.044` paired/s) to `16.667 ms` (`60 FPS` equivalent) requires an average reduction of **`~1.84–2.26 ms`** — **plus** eliminating the `25.57–26.71 ms` P95 / `28.85–29.36 ms` P99 tails, and validating `worker-nice` traversal/loading, heavier scenes, and unique physical scanout cadence. (`overlap_blocked_by_screen` is now resolved in `P3-T8` via `06-overlap-screen-effects.patch`.)

---

## Current Bottleneck Profile (`P2-T7`, `phase2-oz`)

| Component | `P2-T7` Measured (`ms`) | Notes |
|---|---:|---|
| Whole-frame interval (avg / P50 / P95 / P99) | `20.752` / `16.89` / `34.18` / `39.03` | Median is already near 60 Hz; **tail spikes** pull the average up by `3.86 ms`. |
| CPU `game_ms` (avg over `3,485` frames) | `20.442` | Split into `redraw=9.686`, `submit=4.707`, `gx2_wait=5.432`, `artwork/idle`. |
| GX2 27 MHz GPU interval (TV / DRC / Total) | `8.259` / `3.773` / `11.997` | Now well below `16.67 ms` in the settled scene! |
| Integrated server | `19.994 TPS` | Healthy on `-Oz` without `worker-nice`. |

Unlike RC 29–70 (where GPU/HUD synchronization dominated at `40–62 ms`), **`P2-T7` is now primarily CPU-bound and spike-bound** (`redraw 9.69 + submit 4.71 + gx2_wait 5.43 = 19.83 ms`, while median GPU envelope is `11.997 ms`).

---

## Phase 3 Priorities (Ordered by Evidence & Expected Yield)

### 1. Identify and Reduce Missed Frame Deadlines (Spike Attribution)
- **Evidence**: `P2-T7` median is `16.89 ms` (60 Hz), but P95 is `34.18 ms` (`> 2x` median), P99 is `39.03 ms`, and `max_gap` is `70.76 ms`.
- **Action**: Use `tools/phase2_spike_analyze.py` on the retained `P2-T7` HZP ring (`7,928 / 8,192` frames, `0` rollover) to attribute every `> 20 ms` frame spike (worker preemption, chunk upload/meshing, save/tick contention, or GX2 wait).
- **Complexity**: Low (offline analysis first). **Confidence**: High.

### 2. Fix Worker-Priority Scheduling Without Starving Simulation
- **Evidence**: `P2-T6` (`gx2-worker-nice.enable`) improved P95 from `60.14 ms` to `35.62 ms`, but `apply_priority_if_enabled()` in `wiiu/loading_host/worker_schedule.c` only exempted `HORIZON_SCHEDULE_ROLE_MAIN` and demoted `HORIZON_SCHEDULE_ROLE_INTEGRATED_TICK` from priority `16` to `20`, collapsing TPS to `17.237` (`9.38 TPS` dips).
- **Action**: Exempt `HORIZON_SCHEDULE_ROLE_INTEGRATED_TICK` (and audit any other deadline-critical roles, e.g. audio/network if applicable) so only background `stream`/`mesh`/`chunk-decode`/`proto-save`/`region-write` workers run at `HORIZON_BACKGROUND_PRIORITY = 20`.
- **Test**: Physical A/B on `P2-T7` baseline; require `>= 19.9 TPS`, zero terrain-readiness regression, and reduced P95/P99.
- **Complexity**: Low. **Confidence**: High.

### 3. Resolve `160-2200` Code-Heap Overflow & Ship a Bootable `opt-level=2` Candidate
- **Evidence**: Both `phase1-opt2` and `phase2-opt2` (`91e6293c...`) failed physical boot with `160-2200` / `-470084` (`LiSetupOneRPL(usb_mic)` / `ZLIB_UncompressFromStream`): `used 482:67065536, free 1:30976`, `needed code heap is (0x04020000)` vs `64 MiB` (`0x04000000`) physical heap — overflowing by `~128 KiB`. Previous static headroom estimates (`5.407 MiB`) did **not** predict physical bootability.
- **Action**: Re-narrow the `opt-level=2` crate list (e.g., revert 1–2 non-hot crates from `05-cargo-phase2-opt2-profile.toml` back to `-Oz`, aiming for `>= 256–512 KiB` safety margin below `phase2-opt2`'s expanded `.text`), verify physical boot, and measure isolated `opt-level=2` CPU reduction on `redraw` (`9.69 ms`) and `submit` (`4.71 ms`). Do **not** treat saving exactly `128 KiB` as a boot guarantee.
- **Complexity**: Low–Medium. **Confidence**: High (for CPU `redraw`/`submit` savings once booted).

### 4. Investigate Both-Output Scaled MEM1 Placement (`TV + GamePad`)
- **Evidence**: `P2-T4`/`P2-T7` placed `tv_color` (`4,700,160 B`) + `tv_depth` (`4,700,160 B`) in MEM1 (`13,516,780 B` free -> `4,112,364 B` remaining), cutting TV GPU span by **32.8%** (`16.912 -> 11.360 ms` in `P2-T4`).
- **Action**: Determine exact aligned byte size of fixed-75% GamePad (`641×360`) color + depth buffers against the `4,112,364 B` (`largest_aligned=4,110,336 B`) remaining MEM1 capacity **before** attempting any larger WHB memory architecture change. If both fit (or if `drc_color` alone fits), test physically with strict `result=active` + `retired_and_freed` receipts.
- **Complexity**: Low–Medium. **Confidence**: Medium–High (DRC GPU span is currently `3.773 ms`, so potential gain is `~1–1.5 ms`).

### 5. Reduce Remaining CPU `redraw` (`9.69 ms`) & `submit` (`4.71 ms`) + Improve Concurrency
- **Action**: Profile CPU hotspots inside `redraw` and `submit` (with `opt-level=2` active), reduce redundant state/uniform/matrix work across TV + GamePad, and evaluate remaining `5.432 ms` `gx2_wait` causes.
- **Complexity**: Medium.

### 6. Heavy Scenes, Active Traversal, Unique Scanouts & Broader Qualification
- **Action**:
  - Verify **unique physical scanout cadence** (not only paired submissions) at 48–60 Hz.
  - Test **Village traversal**, heavier `200+`-section scenes, and **conservative visibility correctness** across varied caves/overhangs/water/nether/end scenes (`visgraph_cull`).
  - Continue loading-time (`< 60 s` target), memory, automatic DRS (`30`/`60` Hz), online mode, and full functional qualification.
