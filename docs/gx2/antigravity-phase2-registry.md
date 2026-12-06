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

## File Ownership & Status

| Workstream | Worker / Model | Owned Files | Markers (Default OFF) | Status |
|---|---|---|---|---|
| **Worker A: Re-Z & Scheduling** | `rez-sched` (Gemini 4 Neon High) | `wiiu/gx2_terrain/{terrain_rez.h,terrain.h,terrain.c,src/lib.rs,tests/rez.c}`, `wiiu/loading_host/{loading_host.c,loading_host.h,lib.rs}` | `gx2-rez-terrain.enable`, `gx2-frame-overlap.enable` | **Verified PASS** (`gx2_terrain` 10/10 + 23/23, `tests/rez.c`, `tests/buffers.c`, Cemu `p2-rez-terrain` & `p2-frame-overlap-fixed`) |
| **Worker B: Physical MEM1** | `mem1-alloc` (Gemini 4 Carbon High) | `wiiu/loading_host/{world_scale.c,world_scale.h,world_scale.rs}`, `wiiu/diagnostics/gx2-mem1-probe/*` | `gx2-mem1-tv-depth.enable`, `gx2-mem1-tv-color.enable`, `gx2-mem1-tv-cbdb.enable`, `gx2-mem1-drc-cbdb.enable` | **Verified PASS** (8/8 C host tests, 5/5 Rust tests, PowerPC `-Wall -Wextra -Werror`, Cemu `p2-mem1-tv-cbdb`) |
| **Worker C: Loader & Spikes** | `cpu-spikes` (Gemini 4 Hydrogen Medium) | `tools/{phase2_code_heap_audit.py,test_phase2_code_heap_audit.py,phase2_spike_analyze.py,test_phase2_spike_analyze.py}`, `wiiu/loading_host/worker_schedule.{c,h}`, `crates/horizon-client-platform/src/cafe_profile.rs`, `05-cargo-phase2-opt2-profile.toml` | `gx2-worker-nice.enable`, narrow `opt-level=2` profile | **Verified PASS** (`phase2_code_heap_audit` 3/3, `phase2_spike_analyze` 2/2, `horizon-client-platform` 16/16, `phase2-opt2` `5.408 MiB` headroom) |
| **Coordinator** | `coordinator` (Gemini 4 Neon High) | `wiiu/loading_host/gx2_profile.{c,h}`, `lib.rs` `prepare()` drain fix, builds, Cemu qualification, registry, git integration | All Phase 1 + Phase 2 switches | **Complete** |
| **Stage B Audit** | `verifier-p2` (Gemini 4 Neon High) | Read-only audit of Stage A+fix patches, host tests, `0x04020000` code-heap calibration, and all 6 Cemu runs | All | **Final Verdict: PASS (0 blockers)** |

## Native Packages & Calibrated Code-Heap Gate (`0x04020000`)

Calibrated against physical `w1-t3-opt2-160-2200` (`0x04020000` = `67,239,936 B` needed vs `67,096,512 B` contiguous donor heap, identifying `6,196,032 B` omitted system RPL/loader overhead; gate requires `>= 4.0 MiB` true physical headroom):

| Build Arm | Profile | `HorizonWiiU.rpx` SHA-256 | `HorizonWiiU.wuhb` SHA-256 | Expanded `.text` | True Physical Headroom |
|---|---|---|---|---:|---:|
| `phase2-oz` | Workspace `-Oz` | `cbd141e1c3e4e24840c7fa4b3892b18c80715b7417e92e83e9d01c3735730738` | `51ef8b897f2e16d315843472e92ec95f3591cffa14657f954802b1a490c36821` | `47,009,720 B` | `6,109,312 B` (**5.826 MiB**) |
| `phase2-opt2` | Narrow `opt-level=2` (`glam`, `horizon-core`, `horizon-terrain-data`, `horizon-wiiu-gx2-terrain`, `horizon-wiiu-loading-host`, `flate2`; `horizon-client-render` at `-Oz`) | `dc9498c4a567422fc2d44aab1f26ebe2a43abd3d859dec448f0154115b82b049` | `a4455821f2b121bd2802269b11fc5db567f6ef0a3eed241333bcf3372bf3b050` | `47,424,632 B` (`+412,432 B` archive `.text` delta) | `5,670,528 B` (**5.408 MiB**) |

## Cemu Complete-Pass Village Qualification (`Cemu-v2.6-rc70-4d0a4885.exe`, `--cpu-mode multi`)

All 6 arms used fixed 75% (`1440x809` TV + `641x360` GamePad world targets), distinct `1920x1080` TV + `854x480` GamePad PNG captures, `gx2-screen-overlays.enable=1` (`omitted_passes=0x0` in steady state), `gx2-profile.enable=4`, Phase 1 combined baseline markers (`BASE`), `bulk_free=234880920` (`bulk_free_ok=true`), `save_barrier_ok=true`, and `coreinit.exit(0)`:

| Arm | Build (`HorizonWiiU.rpx`) | Extra Markers (beyond `BASE`) | Verified Key Receipts |
|---|---|---|---|
| `p2-control` | `phase2-oz` (`0342673d...`) | *(none)* | `444` steady-state `omitted_passes=0x0` records; clean baseline |
| `p2-rez-terrain` | `phase2-oz` (`0342673d...`) | `gx2-rez-terrain.enable` | `Horizon GX2 ReZ: active=1 db_shader_control=0x00000070 eligible_draws=68 cutout_draws=68`; crisp visual parity |
| `p2-frame-overlap` *(pre-fix)* | `phase2-oz` (`0342673d...`) | `gx2-frame-overlap.enable` | Caught unconditional `prepare()` drain: `overlapped_frames=6360 timestamp_waits=0 forced_drains=6359` |
| **`p2-frame-overlap-fixed`** | `phase2-oz` (`cbd141e1...`) | `gx2-frame-overlap.enable` | **`overlapped_frames=9240 timestamp_waits=9230 fallback_drains=0 forced_drains=9`** (`99.89%` `GX2WaitTimeStamp` retirements) |
| `p2-mem1-tv-cbdb` | `phase2-oz` (`0342673d...`) | `gx2-mem1-tv-cbdb.enable` | `Horizon GX2 MEM1 heap: verified=1 ... base_tag=0x46524d48 owner_tag=0x45585048`, `mode=tv_cbdb result=active` (`mem1_free_before=13516780 -> mem1_free_after=4112364`), `release: result=retired_and_freed draw_done=1 slots=0x3 bytes=9400320 mem1_free_after=13516780` |
| `p2-opt2-narrow` | `phase2-opt2` (`e0290fac...`)* | `gx2-worker-nice.enable` | `Horizon Cafe worker priority guard enabled: background_min_priority=20`; `604` `omitted_passes=0x0` records |

*\*`phase2-oz` (`cbd141e1...`) and `phase2-opt2` (`dc9498c4...`) were both rebuilt from the identical final `prepare()`-fixed source tree and re-audited for code-heap compliance.*

## Non-Blocking Stage B Follow-Up Notes (`verifier-p2`)

1. Custom-pack fallback `terrain_animation.update()` (`wiiu/loading_host/lib.rs:2515-2526`, when `self.resident_animations` is `None`) should call `horizon_loading_host_drain_overlap()` before patching the live terrain atlas; stock vanilla packs use `resident_animations`.
2. Call `horizon_loading_host_drain_overlap()` directly inside `app_released` (`wiiu/loading_app/main.c:30-36`) before physical HOME-menu soak testing with `gx2-frame-overlap.enable`.

## Minimal Physical Wii U Test Matrix (`COM7` Serial, Fixed 75%, RD 6, SD 5, DRS Off, `>= 60 s` Settled)

Preserve `G:\wiiu\apps\HorizonWiiU\HorizonWiiU.wuhb.rc70-pre-quad-20261204` (`b97e7de1...`), keep `gx2-profile.enable=4` + `gx2-screen-overlays.enable=1` (`omitted_passes=0x0`), and keep dwell to `60–65 s` settled to avoid `playing` HZP ring rollover:

1. **P2-T1 (`phase2-oz` Control):** `BASE` markers -> verify parity with Phase 1 `w2-t10-combined-winners` (`~23.88` paired/s).
2. **P2-T2 (`phase2-oz` + Re-Z):** `BASE + gx2-rez-terrain.enable` -> verify `Horizon GX2 ReZ: active=1 db_shader_control=0x00000070` + visual parity + paired/s delta.
3. **P2-T3 (`phase2-oz` + Frame Overlap):** `BASE + gx2-frame-overlap.enable` -> verify `timestamp_waits >> forced_drains` + whole-frame `paired/s` gain.
4. **P2-T4 (`phase2-oz` + Physical MEM1):** `BASE + gx2-mem1-tv-cbdb.enable` -> verify `Horizon GX2 MEM1: mode=tv_cbdb result=active` (resolving Phase 1 `unverified_arena`) + `retired_and_freed` + paired/s delta.
5. **P2-T5 (`phase2-opt2` + Worker Nice):** `BASE + gx2-worker-nice.enable` on `phase2-opt2` (`a4455821...`) -> verify physical boot past `160-2200` + `p95`/spike reduction + CPU time delta.
6. **P2-T6 (Combined Phase 2 Winners):** Combine only individually verified physical winners on `phase2-opt2` (if P2-T5 boots cleanly) or `phase2-oz`.
