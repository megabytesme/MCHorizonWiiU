# Phase 1 Supervised Physical Wii U Qualification Batch

This runbook defines the supervised physical hardware qualification batch for **Phase 1** on Nintendo Wii U (`antigravity/native-performance-phase1`).

> **Evidence boundary:** Cemu (`--cpu-mode multi`) verifies runtime activation, complete-pass (`omitted_passes=0x0`) execution, dual-output rendering, save integrity, and `234,880,920 B` GX2 bulk heap recovery. **No physical speedup is claimed until measured on real Wii U hardware.**

---

## 1. Verified Package Identities (Check SHA-256 Before Copying to SD)

| Role | Artifact Path | SHA-256 | Aroma Code-Heap Headroom |
|---|---|---|---|
| **`phase1-oz` (`HorizonWiiU.wuhb`)** | `C:\dev\personal\MCHorizonWiiU-artifacts\antigravity-phase1-20261204\phase1-oz\HorizonWiiU.wuhb` | `314eec785412be46e9afe17b833c23fa3edf64a1eafa881c37a9c1606c02e037` | `12,325,632 B` (**11.75 MiB**) |
| **`phase1-opt2` (`HorizonWiiU.wuhb`)** | `C:\dev\personal\MCHorizonWiiU-artifacts\antigravity-phase1-20261204\phase1-opt2\HorizonWiiU.wuhb` | `ebd72555bde8769b6d0d0cdb0b2bdf66419f7aa0f5d718df3a8e080dad12b521` | `6,052,608 B` (**5.77 MiB**) |
| **Historical RC70 Rollback (`HorizonWiiU.wuhb`)** | `C:\dev\personal\MCHorizonWiiU-artifacts\recovery-2026-12-03\HorizonWiiU.wuhb` | `b97e7de16f8c4888927e8a8f9f3abeb8e3bf578179f727294acf47bb6f472d29` | Verified SD rollback |
| **Corrected Re-Z Diagnostic (`gx2-rez.wuhb`)** | `C:\dev\personal\MCHorizonWiiU-artifacts\gx2-rez-pair-fence-20261204\gx2-rez.wuhb` | `52efdf7eb2eba85c07475ed207c0e769f8b062e212120b33ade8e6f14a3f46bf` | Standalone diagnostic |

*(Associated RPX SHA-256s: `phase1-oz` = `87adbf637edb3a3cefa875b56efcb31d78390af7388425165829c99c7e85a383`, `phase1-opt2` = `e1e36ab5eb02f411c45f3b591a454fb40becbf6261d51a78c83c4573132bc577`.)*

---

## 2. Mandatory Test Conditions & Ring-Rollover Prevention

Apply these exact baseline settings in `/vol/external01/wiiu/apps/HorizonWiiU/` (`G:\wiiu\apps\HorizonWiiU\`) for **every** acceptance run (Tests 1–10):

- **`options.txt`**: `renderDistance:6`, `simulationDistance:5`, `inactivityFpsLimit:"minimized"` (**Minimized-only**; keep AFK throttling off).
- **`horizon-graphics.txt`**: `preset:full_performance`, `resolutionScale:75`, `dynamicResolution:false` (fixed 75%, `1440x809` TV + `641x360` GamePad, `surface_bytes=11378688`).
- **`gx2-profile.enable`**: exact 1 byte `4` (no trailing newline).
- **`gx2-screen-overlays.enable`**: `1` (required in **every** acceptance arm so `omitted_passes=0x0` and screen effects are never omitted).
- **World & view**: use the same saved world (`RC29-Qualification` / fixed stationary viewpoint) and wait until initial chunk/section counts settle (`tv_sections == gamepad_sections > 0`).
- **Prevent profile ring rollover (`CAPACITY = 4096`)**:
  - `gx2_profile.c` retains the last `4096` frames in `gx2-profile-session.hzp`. At ~20 FPS, `4096` frames is ~204 seconds; at 60 FPS, `4096` frames is ~68 seconds.
  - Keep stationary gameplay dwell to **60–75 seconds** after chunk settling, then pause -> Save & Quit cleanly back to Night so `gx2-profile-session.hzp` retains the entire stationary gameplay window (`overwritten_frames == 0`) and logs `hosted save barrier completed` + `bulk_free=234880920`.
  - Archive the fresh serial capture (`serial-00000001.jsonl`) and `gx2-profile-session.hzp` into a dedicated folder **before** changing any `gx2-*.enable` marker.

---

## 3. Priority Wave 1 (Run & Analyze First — Tests 1–4)

Run these 4 tests first and analyze with `tools/phase1_physical_analyze.py` before proceeding to Tests 5–10:

| Test | Package | Extra Marker(s) (besides `gx2-profile.enable=4` & `gx2-screen-overlays.enable`) | Required Serial Activation Receipt(s) | Decision / Pass Criteria |
|---|---|---|---|---|
| **1. Stock Control** | `phase1-oz` | *(none)* | `omitted_passes=0x0`; **0** Phase 1 feature lines | Baseline physical paired FPS, frame pacing (`median_ms`/`p95_ms`), CPU wall (`redraw`/`submit`/`gx2_wait`/`game_ms`), GPU `tv_ticks`/`drc_ticks`, `234,880,920 B` exit heap |
| **2. MEM1 TV CB+DB** | `phase1-oz` | `gx2-mem1-tv-cbdb.enable` | `Horizon GX2 MEM1: mode=tv_cbdb result=active foreground=1 tv_color=mem1 tv_depth=mem1 ...` + `omitted_passes=0x0` | Measure GPU `tv_ticks` & whole-frame FPS delta vs Test 1. **If substantial physical GPU gain:** prioritize Phase 2 relocation of WHB full-res depth buffers to MEM2 to fit both TV & DRC in MEM1 |
| **3. Selective `opt-level=2`** | `phase1-opt2` | *(none)* | `omitted_passes=0x0`; **0** Phase 1 feature lines | Measure CPU `redraw_ms`/`game_ms`/TPS & whole-frame FPS delta vs Test 1. **If substantial CPU gain:** investigate additional measured hot paths in Phase 2 within `>= 3 MiB` headroom |
| **4. Grouped Opaque (No Extra Backcull)** | `phase1-oz` | `gx2-grouped-opaque.enable` | `Horizon GX2 grouped opaque mesher enabled` + `grouped=1 opaque_shader=1 ... opaque_backcull=0` + `omitted_passes=0x0` | Measure GPU & whole-frame delta vs Test 1 with stock two-sided rasterization; verify foliage/water/cutout parity |

---

## 4. Remaining Physical Queue (Tests 5–10)

| Test | Package | Extra Marker(s) | Required Serial Activation Receipt(s) | Purpose / Gate |
|---|---|---|---|---|
| **5. Opaque Backface Culling** | `phase1-oz` | `gx2-grouped-opaque.enable`, `gx2-opaque-backcull.enable` | `grouped=1 opaque_shader=1 ... opaque_backcull=1` + `omitted_passes=0x0` | Separate comparison vs Test 4 (`opaque_backcull=0`); reject on any missing/culled solid faces |
| **6. Tiled Terrain Atlas** | `phase1-oz` | `gx2-tiled-atlas.enable` | `Horizon GX2 tiled terrain atlas active: mode=1d_thin1` + `patch:` + `omitted_passes=0x0` | Measure texture-fetch GPU delta vs Test 1; reject on any UV/mip/animation corruption |
| **7. Conservative VisGraph** | `phase1-oz` | `gx2-visgraph-cull.enable` | `Horizon GX2 visgraph culling enabled: mode=connectivity_only sees_camera=0` + `culled>0 fallback=0` | Measure section reduction + FPS delta; reject on any missing visible terrain/overhangs |
| **8. Explicit GX2 Flushes** | `phase1-oz` | `gx2-world-setup-flush.enable`, `gx2-tv-post-submit-flush.enable` | `world_setup_flush=enabled`/`active` + `tv_post_submit_flush=enabled`/`active` | Measure `gx2_wait_ms` / GPU overlap stability vs Test 1 |
| **9. CPU Affinity Comparison** | `phase1-oz` | `gx2-core-pin.enable`, `gx2-worker-observe.enable` | `Horizon Cafe core pinning enabled:` + `Horizon Cafe worker observe role=` (0 Core 1 worker visits) | Measure CPU scheduling / `game_ms` / TPS stability vs Test 1 |
| **10. Combined Qualified Winners** | Winning build (`oz` or `opt2`) | **ONLY** markers that individually passed Tests 2–9 | All winning receipts + `omitted_passes=0x0` | **Never auto-enable unqualified switches.** Measure cumulative physical FPS toward/past 30 FPS |

---

## 5. Separate Diagnostic Tracks (Do Not Mix Into Stationary Control)

1. **Track A — Forward-Cone Streaming (`gx2-forward-stream.enable`)**:
   - Test on the **original Village traversal workload** (not stationary dwell), comparing against `phase1-oz` without `gx2-forward-stream.enable`.
   - Require `Horizon Cafe forward-cone ... enabled` receipts (`streaming`, `remote_chunks`, `lan_hub`) and compare `eligible_wall_fraction` + traversal pop-in.
2. **Track B — Corrected Re-Z Diagnostic (`gx2-rez.wuhb`, SHA-256 `52efdf7eb2eba85c07475ed207c0e769f8b062e212120b33ade8e6f14a3f46bf`)**:
   - Standalone **GX2 Re-Z Diagnostic** run (opens no world) following `wiiu/diagnostics/gx2-rez/README.md`.
   - Require visual/parity pass, final result, **48 positive per-output paired GPU samples**, and clean exit.

---

## 6. Automated Capture Analysis Commands

```powershell
# Inspect one physical capture directory (checks 0x0 passes, activation receipts, ring rollover, heap):
python tools\phase1_physical_analyze.py inspect <capture-dir> --arm t1-stock --serial-first-seq 1 --serial-last-seq 9999999

# Compare any trial capture against Test 1 Stock Control:
python tools\phase1_physical_analyze.py compare <test1-control-dir> <trial-dir> --control-arm t1-stock --trial-arm t2-mem1-tv-cbdb
```

---

## 7. Cemu Complete-Pass (`omitted_passes=0x0`) Pre-Qualification Summary

All 7 complete-pass arms below were qualified on the final binaries (`phase1-oz` `87adbf63...`, `phase1-opt2` `e1e36ab5...`) in `Cemu-v2.6-rc70-4d0a4885.exe` (`--cpu-mode multi`), verifying `1440x809` + `641x360` world targets, distinct `1920x1080` + `854x480` PNGs, `omitted_passes=0x0` across all steady-state gameplay windows (only the 1st world-entry bootstrap window logged `0x200`), `hosted save barrier completed`, `bulk_free=234880920`, and `coreinit.exit(0)`:

| Cemu Arm (`cemu-final/`) | Build | Markers (`+ gx2-profile.enable=4`) | Steady-State `0x0` / Total | Verified Key Receipts |
|---|---|---|---|---|
| `t1-stock-control` | `phase1-oz` (`87adbf63...`) | `gx2-screen-overlays.enable` | `636 / 638` | `0` Phase 1 switches active |
| `t2-mem1-tv-cbdb` | `phase1-oz` (`87adbf63...`) | `gx2-screen-overlays.enable`, `gx2-mem1-tv-cbdb.enable` | `624 / 626` | `Horizon GX2 MEM1: mode=tv_cbdb result=active ... tv_color=mem1 tv_depth=mem1` |
| `t3-opt2-control` | `phase1-opt2` (`e1e36ab5...`) | `gx2-screen-overlays.enable` | `520 / 522` | `0` Phase 1 switches active (`eligible_wall_fraction=0.6246`) |
| `t4-grouped-opaque-only` | `phase1-oz` (`87adbf63...`) | `gx2-screen-overlays.enable`, `gx2-grouped-opaque.enable` | `648 / 650` | `grouped=1 opaque_shader=1 db_shader_control=0x00000010 opaque_backcull=0` |
| `t5-grouped-opaque-backcull` | `phase1-oz` (`87adbf63...`) | `gx2-screen-overlays.enable`, `gx2-grouped-opaque.enable`, `gx2-opaque-backcull.enable` | `662 / 664` | `grouped=1 opaque_shader=1 db_shader_control=0x00000010 opaque_backcull=1` |
| `t6-tiled-atlas` | `phase1-oz` (`87adbf63...`) | `gx2-screen-overlays.enable`, `gx2-tiled-atlas.enable` | `732 / 734` | `mode=1d_thin1 width=2046 height=2772 pitch=2048 alloc_bytes=22741488`, live patch `rects=1 spans=9` |
| `t7-visgraph-cull` | `phase1-oz` (`87adbf63...`) | `gx2-screen-overlays.enable`, `gx2-visgraph-cull.enable` | `660 / 662` | `mode=connectivity_only sees_camera=0`, `candidates=1363 kept=513 culled=850 fallback=0` |

*Bounding of Tests 8–9 (`flush-pin-observe`, `forward-stream`): already qualified in `cemu/{flush-pin-observe,forward-stream}/` on the immediately prior `phase1-oz` binary (`42ee66a9...`), whose only subsequent diff (`03b16bc`) removed `gx2-screen-overlays.enable` from `init_mem1_placement()`'s `incompatible[]` array (unrelated to flushes, core pinning, worker observation, or forward-cone streaming).*

