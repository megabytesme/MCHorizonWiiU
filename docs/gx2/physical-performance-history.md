# Physical Wii U Performance History

This is the permanent physical Nintendo Wii U performance record for `MCHorizonWiiU` (`Minecraft: Java Edition 26.3` in Rust/GX2), spanning the earlier Codex programme (`RC 26`–`RC 70`) through Antigravity Phase 1 and Phase 2.

> [!IMPORTANT]
> **Measurement & Attribution Rules**
> 1. **Paired submissions ≠ unique physical scanouts:** `paired/s` counts paired TV + GamePad submissions. Unique physical scanout cadence has not yet been independently established at 48–60 Hz.
> 2. **27 MHz GX2 timestamps ≠ pure GPU busy time:** GX2 top-to-bottom intervals bracket GPU execution plus pipeline latency, inter-output gaps, and CPU/driver waits.
> 3. **Workloads are not automatically interchangeable:** Earlier `294`-section (`RC 29`), `174`-section (`RC 38`), `205`/`210`/`215`-section (`RC 70` / Phase 1 stock), and `146`-section visibility-culled (`w2-t10` / Phase 2) runs differ in submitted geometry; conservative visibility correctness across broader scenes remains to be qualified.
> 4. **Emulator vs Hardware:** Cemu multicore/interpreter runs and host-only tests are correctness/functional gates only and are strictly separated from the physical Wii U progression.

---

## 1. Historical Codex Programme Progression (Nov – Dec 2026)

All primary gameplay comparisons below used stock **Full Performance**, fixed **75%** (`1440×809` TV + `641×360` GamePad, `11,378,688 B`), **Render Distance 6**, **Simulation Distance 5**, **DRS off**, and independently rendered TV + GamePad outputs.

| Date / Candidate | Source & Package Identity | Settings & Coverage | Duration / Pairs | Paired/s (`ms/pair`) | P50 / P95 / P99 (`ms`) | GX2 27 MHz Span (TV / DRC / Total) | TPS & Integrity | Notes & Outcome |
|---|---|---|---|---:|---|---:|---|---|
| **2026-11-24** `RC 26` | Port `aa8d4601`, WUHB `cf62fef3...`, RPX `7ad154a1...` | 75%, RD 6, SD 5 | — | — | — | — | `bulk_free` 234.88 MB | Fixed-scale 75% TV/GamePad showed dark world background (resolved later). [rc26](physical-rc26.md) |
| **~2026-11-25** `RC 29` | Port `c231d779772e`, tree `53dae280...` | 75%, **294** sec, `omit=0x8000` (incomplete) | `30.604 s` (`244` pairs) | **7.97** (`125.43`) | `126.09 / 135.05 / 135.05` | `42.59 / 18.45 / 62.36 ms` | `20.00 TPS`; `bulk_free=234880920` | Artwork `38.76 ms`, HUD `GX2DrawDone` inside submit (`60.17 ms`). [scorecard](gameplay-scorecard.md) |
| **2026-11-26** `RC 38` | Port `4f79e04090c3`, WUHB `226116e5...`, RPX `2da87b74...` | 75%, **174** sec, direct HUD `4a` | `98.593 s` (`1,969` pairs) | **19.971** (`50.07`) | `— / — / 54.391` | — | `bulk_free=234880920`; warm entry `106.9 s` | Major baseline jump (`29.965 ms` in HUD callbacks). [rc38](rc38-validation.md) |
| **2026-12-03** `RC 70` Stock | Rollback WUHB `b97e7de1...`, RPX `f23dd591...` | 75%, **205** sec, `0x0 -> 0x200` | `154.929 s` (`2,756` pairs) | **17.782** (`56.24`) | `53.29 / 77.84 / 87.89` | `— / — / 43.414 ms` | Save/exit clean | Incomplete-pass (`0x200` screen effects omitted). [compact](physical-2026-12-03-compact.md) |
| **2026-12-03** `RC 70` + `screen-overlays` | WUHB `b97e7de1...` + `gx2-screen-overlays.enable` | 75%, **205** sec, `0x0` (1 partial) | `145.975 s` (`2,526` pairs) | **17.297** (`57.81`) | `51.95 / 83.63 / 95.58` | `— / — / 41.984 ms` | Save/exit clean | Established complete-pass `0x0` baseline cost. [compact](physical-2026-12-03-compact.md) |
| **2026-12-03** `RC 70` Instrumented Pass | Diagnostic WUHB `fb27ba2a...` | 75%, **209** sec, `0x0` | `334.49 s` (`3,690` loops) | *Instrumented* (`~10 Hz`) | `99.98 / 100.31 / —` | `TV solid=19.38, setup=6.60`; `Total=45.96 ms` | Save/exit clean | Identified solid terrain (`19.38 ms` TV / `8.21 ms` DRC) & HUD submit (`36.45 ms` wall) as top targets. |

---

## 2. Antigravity Phase 1 Physical Results (`antigravity/native-performance-phase1` @ `aa2dcbc`, 2026-12-04)

- **Toolchain & Packages**: Cafe 1.1.1 reconstruction (`/var/tmp/mchorizon-rc70-toolchain-1.1.1`).
  - `phase1-oz`: WUHB `314eec785412be46e9afe17b833c23fa3edf64a1eafa881c37a9c1606c02e037`, RPX `87adbf63...` (`11.75 MiB` est. headroom).
  - `phase1-opt2`: WUHB `ebd72555bde8769b6d0d0cdb0b2bdf66419f7aa0f5d718df3a8e080dad12b521`, RPX `e1e36ab5...` (**booted `160-2200` on hardware**).
- **Fixed Conditions**: `75%` (`1440×809` + `641×360`), RD 6, SD 5, DRS off, `inactivityFpsLimit:"minimized"`, `gx2-screen-overlays.enable=1` (`omitted_passes=0x0`), `gx2-profile.enable=4` (`CAPACITY=4096`).
- **Artifacts**: `C:\dev\personal\MCHorizonWiiU-artifacts\antigravity-phase1-20261204\physical\`.

| Run | Arm & Markers | Window (`pairs`) | Paired/s (`ms/pair`) | Median / P95 (`ms`) | GX2 27 MHz Span (TV / DRC / Total) | TPS | Sec | Rollover | Decision |
|---|---|---:|---:|---:|---:|---:|---:|---|---|
| `w1-t1` | Stock (`phase1-oz`) | `42.634 s` (`645`) | `15.129` | `59.98 / —` | `27.807 / 11.845 / 40.161` | `19.937` | `215` | `0` | Control |
| `w3-r1` | Stock (`>= 60 s` repeat) | `77.103 s` (`1,170`) | **`15.174`** | `60.56 / —` | `28.632 / 12.121 / 40.812` | `19.999` | `210` | `0` | **Control baseline** |
| `w1-t4` | `grouped_opaque` | `56.760 s` (`1,145`) | `20.173` (`+33.3%`) | `43.67 / —` | `19.587 / 8.098 / 27.510` | `20.014` | `215` | `0` | Winner |
| `w3-r2` | `grouped_opaque` (`>= 60 s` repeat) | `60.772 s` (`1,217`) | **`20.026`** (`+32.0%`) | `-16.24 ms` vs `w3-r1` | `-13.637 ms` vs `w3-r1` | `19.993` | `210` | `0` | **Verified Winner** |
| `w2-t5` | `grouped_opaque + opaque_backcull` | `75.0 s` | `19.730` (`-2.2%` vs `w1-t4`) | — | `— / — / 27.098` | — | `215` | `0` | **Rejected** (slower) |
| `w2-t6` | `grouped_opaque + tiled_atlas` | `115.2 s` (`2,798`) | `24.327` | `34.99 / —` | `17.110 / 7.602 / 24.648` | — | `215` | `true (3,100)` | Rolled over; repeated in `w3-r3` |
| `w3-r3` | `grouped_opaque + tiled_atlas` (`>= 60 s` repeat) | `60.868 s` (`1,400`) | **`23.001`** (`+51.6%` vs `w3-r1`) | `36.76 / 64.29` | `17.893 / 7.349 / 25.425` | `20.010` | `210` | `0` | **Verified Winner** |
| `w2-t7` | `grouped_opaque + visgraph_cull` | `58.5 s` | `21.690` (`+7.5%` vs `w1-t4`) | — | — | — | `136` | `0` | **Winner** (visually verified) |
| `w2-t8` | `grouped_opaque + world_setup_flush + tv_post_submit_flush` | `62.8 s` | `22.825` (`+13.2%` vs `w1-t4`) | — | `16.597 / 7.831 / 24.523` | — | `210` | `0` | **Winner** |
| `w2-t9` | `grouped_opaque + core_pin` | `64.8 s` | `21.405` (`+6.1%` vs `w1-t4`) | — | — | — | `210` | `0` | **Winner** |
| **`w2-t10`** | **Combined Phase 1 Baseline** (`grouped_opaque + tiled_atlas + visgraph_cull + flushes + core_pin`) | `80.748 s` (`1,928`) | **`23.877`** (`+57.3%` vs `w3-r1`) | **`34.00 / 59.15`** | **`16.541 / 6.513 / 22.922`** | **`20.000`** | **`146`** | **`0`** | **Provisional Baseline** (`game=41.48, gx2_wait=20.91 ms`, `bulk_free=234880920`) |

### Standalone Physical Re-Z Diagnostic (`w3-r4-rez-diagnostic`, 2026-12-04)
- **Package**: `HorizonReZ.wuhb` SHA-256 `52efdf7eb2eba85c07475ed207c0e769f8b062e212120b33ade8e6f14a3f46bf`.
- **Parity**: `GX2 ReZ parity stage result=PASS`, `GX2 ReZ fixture result=PASS` (`28` repeated dual-output controls, wrong-KILL negative control `diff=97682` TV / `17542` GamePad).
- **27 MHz GPU Intervals (`48` paired samples)**:
  - TV (`1920×1080`): `0` far `1.597 -> 1.433 ms` (`-10.3%`); `8` far order 0 `11.574 -> 7.132 ms` (`-38.4%`); `8` far order 1 `11.586 -> 8.652 ms` (`-25.3%`); `24` far order 0 `31.770 -> 18.239 ms` (`-42.6%`); `24` far order 1 `31.834 -> 22.803 ms` (`-28.4%`).
  - GamePad (`854×480`): `0` far `0.294 -> 0.265 ms` (`-9.8%`); `8` far order 0 `2.111 -> 1.288 ms` (`-39.0%`); `8` far order 1 `2.113 -> 1.571 ms` (`-25.6%`); `24` far order 0 `5.783 -> 3.307 ms` (`-42.9%`); `24` far order 1 `5.784 -> 4.135 ms` (`-28.5%`).

---

## 3. Antigravity Phase 2 Physical Results (`antigravity/native-performance-phase2`, 2026-12-05 – 2026-12-06)

- **Verified Packages**:
  - `phase2-oz`: WUHB `26fd6736ee51211ed24cb019f11e04a2f8813fa5f8c65a4f01afb613c69c9f73`, RPX `9f7247b49efd4c0587f1b274082f6bb0a5a6cbca36f942a7184caa3e5d9935f6` (`CAPACITY=8192` HZP ring).
  - `phase2-opt2`: WUHB `91e6293c9502a1d7f30222525d2f351b2382f13439f3dbcc9401232a59ca800a`, RPX `70e040f6561787403a5a21b98166d9833b5798bcae9e8348f7f25d812e9589bb` (**booted `160-2200` on hardware**).
- **Fixed Conditions**: `BASE` = `gx2-grouped-opaque.enable`, `gx2-tiled-atlas.enable`, `gx2-visgraph-cull.enable`, `gx2-world-setup-flush.enable`, `gx2-tv-post-submit-flush.enable`, `gx2-core-pin.enable`, `gx2-screen-overlays.enable=1` (`omitted_passes=0x0`), `gx2-profile.enable=4` (`CAPACITY=8192`). Fixed `75%` (`1440×809` + `641×360`, `11,378,688 B`), RD 6, SD 5, DRS off, Minimized-only inactivity limiting, settled `146`-section Village (`tv_sections=146`, `gamepad_sections=146`).
- **Artifacts**: `C:\dev\personal\MCHorizonWiiU-artifacts\antigravity-phase2-20261205\physical\`.

| Arm | Build & Extra Markers | Settled Window (`pairs`) | Paired/s (`ms/pair`) | P50 / P95 / P99 (`ms`) | CPU Wall (`game` / `gx2_wait` `ms`) | GX2 27 MHz Span (TV / DRC / Total `ms`) | TPS | HZP Retained (`playing`) | Decision & Key Receipts |
|---|---|---:|---:|---:|---:|---:|---:|---|---|
| **P2-T1** | `phase2-oz` + `BASE` | `64.701 s` (`1,556`) | **24.049** (`41.582`) | `34.09 / 60.14 / 66.57` | `41.229 / 20.807` | `16.912 / 6.145 / 22.786` | `20.000` | `6,050 / 8,192` (`2,718`, `0` rollover) | **Control baseline** (`save_barrier_ok`, `bulk_free=234880920`). |
| **P2-T2** | `phase2-oz` + `BASE + gx2-rez-terrain.enable` | `98.610 s` (`2,595`) | **26.316** (`38.000`, **+9.4%**) | `33.53 / 54.10 / 57.60` | `37.725 / 20.200` | `15.107 / 6.108 / 20.866` | `20.008` | `7,059 / 8,192` (`3,710`, `0` rollover) | **Winner**. `ReZ: active=1 db_shader_control=0x00000070 eligible_draws=222 cutout_draws=222`; visuals clean (`seq=134` UART collision excluded). |
| **P2-T3** | `phase2-oz` + `BASE + gx2-frame-overlap.enable` | `62.465 s` (`1,818`) | **29.104** (`34.359`, **+21.0%**) | `33.40 / 41.79 / 43.90` | `33.772 / 10.733` (`3.9–5.0` late) | `15.110 / 4.113 / 19.583` | `19.899` | `6,382 / 8,192` (`3,003`, `0` rollover) | **Winner**. `overlapped_frames=2160 timestamp_waits=2159 fallback_drains=0 forced_drains=0`, `direct_hud_wait=0.0`, clean `HOME` foreground release + save. |
| **P2-T4** | `phase2-oz` + `BASE + gx2-mem1-tv-cbdb.enable` | `80.512 s` (`2,056`) | **25.537** (`39.159`, **+6.2%**) | `33.76 / 52.21 / 55.11` | `38.888 / 18.978` | **`11.360`** / `6.363` / **`17.095`** | `19.997` | `6,463 / 8,192` (`3,199`, `0` rollover) | **Winner**. `MEM1 mode=tv_cbdb result=active mem1_free_before=13516780 mem1_free_after=4112364`; `retired_and_freed submitted=46227 retired=46227`. |
| **P2-T5** | `phase2-opt2` + `BASE` | — | — | — | — | — | — | — | **Boot FAIL (`160-2200`)**. `LiSetupOneRPL(usb_mic) err=-470084`, `used 482:67065536, free 1:30976`, `needed 0x04020000` vs `64 MiB` heap. |
| **P2-T6** | `phase2-oz` + `BASE + gx2-worker-nice.enable` | `76.349 s` (`2,278`) | `29.837` (`33.516`) | `33.41 / 35.62 / 37.32` | `33.276 / 19.624` | `14.389 / 6.472 / 20.787` | **`17.237`** | `7,371 / 8,192` (`3,439`, `0` rollover) | **REJECTED**. Starved integrated server down to `9.38–12.99 TPS` dips (`HORIZON_SCHEDULE_ROLE_INTEGRATED_TICK` demoted to prio `20`). |
| **P2-T7** | `phase2-oz` + `BASE + Re-Z + Overlap + MEM1` | `72.321 s` (`3,485`) | **`48.188`** (`20.752`, **+100.4%**) | **`16.89 / 34.18 / 39.03`** | **`20.442 / 5.432`** | **`8.259 / 3.773 / 11.997`** | **`19.994`** | `7,928 / 8,192` (`4,622`, `0` rollover) | **Combined Checkpoint**. `ReZ=active`, `MEM1=active` (`40082/40082` retired), `overlapped=3720 timestamp_waits=3719 fallback=0 forced=0`, `save_barrier_ok`, `bulk_free=234880920`. |

---

## 4. Antigravity Phase 3 Physical Results (`antigravity/native-performance-phase3`, 2026-12-06+)

- **Packages**:
  - `phase3-oz`: WUHB `bd7e6db61a660c7520710f5241fbe07c40f39b0c28b37ab0329068bc9ff5806b`, RPX `5542960fce2bc4fe7d0f4383637183169fa96ff549f1af112a08c91c467f4adf`.
  - `phase3-opt2`: WUHB `04afb327c20339b1cfba81b2a73b1ffb1252fb8718eae7f259cbeff44b7dd74f`, RPX `b5640b698bf6240f72c4d808b776e7deaf54d4ce54cd637092e2f2da145f63ef`.
- **Base Markers (`P2-T7`)**: `BASE` + `gx2-rez-terrain.enable` + `gx2-frame-overlap.enable` + `gx2-mem1-tv-cbdb.enable`. Fixed `75%` (`1440×809` + `641×360`, `11,378,688 B`), RD 6, SD 5, DRS off, Minimized-only inactivity limiting, `omitted_passes=0x0`, `gx2-profile.enable=4` (`CAPACITY=8192`).
- **Artifacts**: `C:\dev\personal\MCHorizonWiiU-artifacts\antigravity-phase3-20261206\physical\`.

| Arm | Build & Extra Markers | Window (`pairs`) | Paired/s (`ms/pair`) | P50 / P95 / P99 (`ms`) | CPU Wall (`game` / `gx2_wait` `ms`) | GX2 27 MHz Span (TV / DRC / Total `ms`) | TPS | HZP Retained (`playing`) | Decision & Key Receipts |
|---|---|---:|---:|---:|---:|---:|---:|---|---|
| **P3-T1** | `phase3-oz` + `P2-T7` | `113.067 s` (`2,936`; settled `146`-sec `78.573 s`, `2,063`) | **25.967** (`38.510`; settled **26.256**) | `33.88 / 52.86 / 56.79` (settled `33.85 / 51.79 / 54.54`) | `38.094 / 15.055` (`redraw=11.703`, `submit=9.537`) | `10.892 / 5.617 / 15.957` | `20.094` | `6,457 / 8,192` (`3,221`, `0` rollover) | **Phase 3 Control**. `invalid_game_steps=0`, `ReZ=active`, `MEM1=tv_cbdb active` (`40138/40138` retired), `save_barrier_ok`, `bulk_free=234880920`. Late settled windows (`t_ms=135005..137006`) locked at `29.985/s` (`CPU 5.49+5.80=11.29 ms`, `gx2_wait=20.90 ms`) due to `15.96 ms` GPU + pre-TV `wait_flip` crossing the `16.67 ms` VSync cliff. |
| **P3-T2** | `phase3-oz` + `P2-T7` + `gx2-worker-nice.enable` | `96.656 s` (`2,756`; settled `146`-sec `60.359 s`, `1,691`) | **28.513** (`35.071`, **+9.8%**; settled **28.016**) | `33.38 / 46.67 / 51.78` (settled `33.40 / 46.86 / 51.75`) | `34.745 / 17.569` (`redraw=8.186`, `submit=7.662`) | `10.163 / 5.963 / 16.140` | **`20.050`** | `6,182 / 8,192` (`3,098`, `0` rollover) | **Winner**. `protected={main,integrated-tick,region-write} demoted={stream,mesh,proto-save,chunk-decode}`. Eliminated `P2-T6` TPS starvation, cut `redraw` `-30.0%`, `submit` `-19.7%`, isolated spikes `59 -> 3`, `P95` `-6.19 ms`, `save_barrier_ok`, `bulk_free=234880920`. |
| **P3-T3** | `phase3-opt2` + `P2-T7` (no `worker-nice`) | `119.155 s` (`3,449`; settled `>=60 s` `78.588 s`, `2,334`) | **28.946** (`34.547`, **+11.5%**; settled **29.699**) | `33.14 / 47.15 / 50.78` (settled `33.00 / 45.91 / 48.63`; HZP `33.10 / 54.19 / 77.84`) | `36.083 / 15.663` (`redraw=10.871`, `submit=8.106`; settled `7.968 / 7.489`) | `11.247 / 5.652 / 16.900` | `19.806` (settled **`20.003`**) | `6,692 / 8,192` (`3,480`, `0` rollover) | **Winner (Booted cleanly)**. `phase3-opt2` (`04afb327...`) booted past `160-2200` with `0x0` settled omitted passes, cut settled `redraw` to `7.968 ms` & `submit` to `7.489 ms`, `isolated_spikes=43`, `save_barrier_ok`, `bulk_free=234880920`. Serial capture was briefly split mid-run (1 missing window at split; HZP unaffected). |
| **P3-T4** | `phase3-oz` + `P2-T7` + `gx2-mem1-all-cbdb.enable` (replacing `tv-cbdb`) | `129.246 s` (`3,405`; settled `>=60 s` `88.731 s`, `2,332`) | **26.345** (`37.958`, **+1.5%**; settled **26.282**) | `33.50 / 52.07 / 56.36` (settled `33.45 / 50.72 / 53.72`; HZP `33.58 / 58.89 / 79.01`) | `39.394 / 15.672` (`redraw=12.314`, `submit=9.579`; settled `9.755 / 9.537`) | `11.811 / 5.994 / 17.805` | `19.769` (settled **`20.038`**) | `6,748 / 8,192` (`3,407`, `0` rollover) | **Verified / Slight gain**. `mode=all_cbdb result=active fallback_reason=none` (`11,378,688 B` across all 4 surfaces, `mem1_free_after=2129900`), `MEM1 release` `retired=42948/42948 slots=0xf mem1_free_after=13516780`, `save_barrier_ok`, `bulk_free=234880920`. Still VSync-quantized near 30 Hz without `defer-flip`. |
| **P3-T5** | `phase3-oz` + `P2-T7` + `gx2-overlap-defer-flip.enable` | `119.354 s` (`3,180`; settled `>=60 s` `76.763 s`, `2,025`) | **26.643** (`37.533`, **+2.6%**; settled **26.380**) | `33.56 / 53.52 / 56.15` (settled `33.48 / 50.95 / 54.28`; HZP `33.61 / 61.00 / 77.39`) | `39.397 / 16.524` (`redraw=11.787`, `submit=9.303`; settled `8.734 / 8.999`) | `11.581 / 6.431 / 18.011` | `19.840` (settled **`19.997`**) | `6,348 / 8,192` (`3,183`, `0` rollover) | **Verified / Slight gain**. `overlap_defer_flip=enabled`, `<= 16.7 ms = 6.0%` (`190` frames), `isolated_spikes=44`, `MEM1 release retired=40643/40643`, `save_barrier_ok`, `bulk_free=234880920`. Without `worker-nice` or `opt2`, settled `redraw+submit` (`17.73 ms`) and GPU (`18.01 ms`) still cross `16.67 ms` VSync. |
| **P3-T6** | `phase3-oz` + `P2-T7` + `gx2-grouped-solid-cache.enable` | `113.085 s` (`3,466`; settled `>=60 s` `72.483 s`, `2,398`) | **30.650** (`32.627`, **+18.0%**; settled **33.084**) | `31.88 / 44.79 / 50.42` (settled **`26.84`** / `43.20 / 47.50`; HZP `27.55 / 59.03 / 80.24`) | `35.314 / 14.719` (`redraw=11.951`, **`submit=6.985`**; settled `8.327 /` **`5.001`**) | `10.606 / 5.425 / 16.031` | **`20.197`** (settled **`20.005`**) | `6,726 / 8,192` (`3,533`, `0` rollover) | **Major Winner**. `grouped solid cache active target=0,1`. Cut settled `submit` to **`5.001 ms`** (`-47.6%` vs `P3-T1`), lifted settled throughput to **`33.084` paired/s** (`+26.0%` vs `P3-T1` settled), `0x0` settled omitted passes, `MEM1 release retired=43221/43221`, `save_barrier_ok`, `bulk_free=234880920`. |
| **P3-T7** | `phase3-opt2` + `P2-T7` + `worker-nice` + `all-cbdb` + `overlap-defer-flip` + `grouped-solid-cache` | `112.445 s` (`5,549`; settled `>=60 s` `74.217 s`, `4,011`) | **`49.349`** (`20.264`, **+90.0%**; settled **`54.044`**) | **`17.02 / 27.70 / 30.27`** (settled **`16.98 / 26.71 / 28.85`**; HZP `17.04 / 31.92 / 38.22`, `<=16.7 ms = 34.0%`) | `20.758 / 7.860` (`redraw=9.662`, `submit=3.206`; settled `10.045 /` **`2.510`**, `gx2_wait=6.204`) | **`8.954 / 2.661 / 11.615`** | `19.787` (settled **`20.036`**) | `8,192 / 8,192` (`8,765` total, `5,554` playing; `0` playing lost) | **Phase 3 Combined Winner (New Peak)**. All 5 Phase 3 mechanisms active (`fallback_drains=0`, `forced_drains=0`, `isolated_spikes=3`, `0x0` settled omitted passes, `MEM1 release retired=44544/44544`, `save_barrier_ok`, `bulk_free=234880920`). Exceeded `P2-T7` (`48.188`), reaching **`54.044` paired/s** settled (`P50 = 16.98 ms`). |
| **A/B/A-A** | `phase2-oz` (`26fd6736...`) + exact `P2-T7` | `106.873 s` (`4,028`; settled `66.375 s`, `2,924`) | `37.690` (settled **`44.053`**) | `25.97 / 40.01 / 45.27` (settled `17.12 / 37.79 / 41.38`) | `24.182 / 4.486` settled (`redraw=11.405`, `submit=7.341`) | `11.574 / 4.281 / 15.855` | `19.818` (settled `20.038`) | `0` `terrain_wait` (`3,120` overlap) | **A/B/A Arm A**. `frame_overlap` active through exit. |
| **A/B/A-B** | `phase3-oz` (`bd7e6db6...`) + exact `P2-T7` | `112.725 s` (`4,718`; settled `74.298 s`, `3,600`) | `41.854` (settled **`48.453`**) | `17.41 / 38.31 / 42.49` (settled `16.93 / 35.42 / 39.56`) | `21.859 / 4.769` settled (`redraw=10.765`, `submit=5.675`) | `9.943 / 4.181 / 14.125` | `19.783` (settled `20.041`) | `0` `terrain_wait` (`3,840` overlap) | **A/B/A Arm B (Zero Regression)**. Matched `P2-T7` (`48.188`) and beat both `phase2-oz` A/A runs; proved `P3-T1`–`P3-T6` drop was `overlap_blocked_by_screen` (`!frame.screen.is_empty()` -> `9.5 ms` `terrain_wait`). |
| **A/B/A-A2** | `phase2-oz` (`26fd6736...`) + exact `P2-T7` | `139.045 s` (`5,391`; settled `98.492 s`, `4,326`) | `38.772` (settled **`43.923`**) | `30.68 / 38.74 / 41.74` (settled `17.23 / 37.32 / 40.11`) | `24.344 / 4.561` settled (`redraw=11.653`, `submit=7.235`) | `10.980 / 4.188 / 15.169` | `19.864` (settled `20.012`) | `0` `terrain_wait` (`4,560` overlap) | **A/B/A Arm A repeat**. Confirmed `phase2-oz` reproducibility (`44.053` / `43.923` paired/s). |
| **P3-T7-R** | `P3-T7` repeat (`phase3-opt2` + all 4 winners) | `102.362 s` (`4,944`; settled `62.177 s`, `3,258`) | **`48.299`** (settled **`52.399`**) | `17.44 / 27.23 / 28.94` (settled **`16.89 / 26.15 / 27.65`**; `<=16.7 ms = 32.2%`) | `19.030 / 6.414` settled (`redraw=10.882`, **`submit=2.413`**) | **`8.816 / 2.824 / 11.640`** | `19.773` (settled **`20.040`**) | `8,192 / 8,192` (`8,465` total, `5,063` playing; `0` playing lost) | **Confirmed Phase 3 Baseline**. `3,720` overlapped frames, `isolated_spikes=3`, `0x0` settled omitted passes, `MEM1 release retired=43343/43343`, `save_barrier_ok`, `bulk_free=234880920`. |

---

## 5. Unsuccessful, Rejected, Inconclusive & Deferred Experiments

Do **not** repeat these without new evidence addressing the exact failure mode recorded below:

| Experiment | Tested? | Observed Result | Root Cause / Limitation | Condition to Revisit |
|---|---|---|---|---|
| **Compact 24-byte / 20-byte terrain** (`RC 69` / `RC 70`) | Partially (`0x200` partial) | `17.623` / `17.905` vs `17.782` stock (`205` sec) | No significant gain in `RC 70`; `partial=1` (`0x200`) invalidated parity gate. | Only if bandwidth-bound after CPU/HUD/overlap bottlenecks are cleared, with `0x0` passes. |
| **Automatic native quads** (`RC 69`) | Cemu diagnostic only | 22/22 Cemu fixture checks passed; physical unmeasured | Superseded by higher-yield grouped opaque + Re-Z + overlap work. | Only if index-fetch bandwidth proves material after 48+ FPS. |
| **Terrain solid-list replay** (`RC 66`–`RC 70`) | Inconclusive | `16.758`–`17.727` paired/s; no admission receipt | `RC 70` physical run emitted zero replay admission receipts; grouped opaque superseded it. | Not needed while grouped opaque draws 146 culled sections cleanly. |
| **Axis / Backface culling (`4b`, `4r`, `opaque_backcull`)** | Yes | `4b`/`4r` dropped visible terrain; `opaque_backcull` `-2.20%` (`w2-t5`) | `4b`/`4r` had geometry bugs; `opaque_backcull` added CPU/state cost exceeding fragment savings. | Re-Z already rejects hidden fragments without backface culling bugs. |
| **Prepared solid frustum (`RC 63`)** | Cemu only | Differed (`48` indices / `114` states), slower CPU stages | Incorrect culling boundary & higher CPU cost; superseded by `visgraph_cull`. | Only if `visgraph_cull` needs tighter frustum pre-rejection. |
| **Cave visibility heuristic (`RC 56`)** | Host/Cemu | Hid visible corridors in exact cave mode | Non-conservative visibility rejection. | `visgraph_cull` uses safe `connectivity_only` (`sees_camera=0`); broader scene parity still required. |
| **HiZ allocation (`gx2-world-hiz`)** | Diagnostic only | Unsuccessful HiZ allocation / unused in gameplay | Re-Z (`db_shader_control=0x00000070`) achieves hardware early/late-Z gains without separate HiZ buffer. | Only if custom HiZ resolves a remaining shader bottleneck. |
| **Packed / gutter atlas remap (`RC 69`)** | Cemu only | Failed compact float addressing (`196`/`558` px diff) | Texture coordinate precision/gutter mismatch. | Superseded by `gx2-tiled-atlas` (`1d_thin1`, `+14.9%`–`+20.6%` physical win). |
| **Phase 1 MEM1 (`w1-t2`)** | **NOT tested** (MEM2 fallback) | `result=unverified_arena`, fell back to MEM2 | `MEMFindContainHeap` failed across WHB buffers on Cafe OS. | **Resolved in Phase 2 (`P2-T4` & `P2-T7`)** via verified MEM1 expanded-heap ownership (`-32.8%` TV GPU span). |
| **Phase 1 & Phase 2 `opt-level=2` (`w1-t3`, `P2-T5`)** | **NOT tested** (boot fail) | `160-2200` / `-470084` (`ZLIB_UncompressFromStream`) | `0x04020000` needed vs `0x04000000` (`64 MiB`) heap (~`128 KiB` over). **Does NOT test `opt-level=2` gameplay speed.** | **Phase 3 priority:** trim `> 128 KiB` (re-narrow 1–2 crates) and verify physical boot before measuring CPU speedup. |
| **Worker-nice (`P2-T6`)** | Yes | `29.837` paired/s, **TPS dropped to `17.237`** (`9.38` dips) | `worker_schedule.c` exempted `MAIN` but demoted `INTEGRATED_TICK` to priority `20`. | **Phase 3 priority:** exempt `INTEGRATED_TICK` (and deadline-critical roles) and re-test. |
