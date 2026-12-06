# Wii U Native Performance Programme: Phase 3 Checkpoint Handover (6 December 2026)

- **Branch**: `antigravity/native-performance-phase3` (branched from `antigravity/native-performance-phase2` @ `9cc1e9aa23cce4ddcc9e71baf3ab45b47656e5b2`, pushed to `origin`)
- **Phase 3 Registry**: [antigravity-phase3-registry.md](antigravity-phase3-registry.md)
- **Permanent Performance History**: [physical-performance-history.md](physical-performance-history.md)
- **Performance Roadmap**: [performance-roadmap.md](performance-roadmap.md)
- **Active Goal**: [active-goal.md](active-goal.md) · [active-goal.json](active-goal.json)

---

## 1. Status at Checkpoint

- **Sustained physical 60 FPS (`<= 16.67 ms`) remains UNMET until supervised physical Wii U runs execute `P3-T1`–`P3-T7`.**
- **Preservation Complete**:
  - `origin/antigravity/native-performance-phase1` @ `aa2dcbcfb88f5db943f3f15dca02ce1efe7e7e93`
  - `origin/antigravity/native-performance-phase2` @ `9cc1e9aa23cce4ddcc9e71baf3ab45b47656e5b2` (reconstructed from `d10f35b` via `tools/apply_antigravity_patches.sh` with zero diff against `/var/tmp/antigravity-phase2-20261205/source`)
  - `origin/antigravity/native-performance-phase3` (all Phase 3 patches `01`..`05` + Cargo profile TOMLs `01`..`02` + host tests + docs)
- **All Phase 3 Offline Deliverables Implemented & Audited (`@verifier` PASS)**:
  1. **Worker-Nice Priority Fix (`gx2-worker-nice.enable`)**: `HORIZON_SCHEDULE_ROLE_MAIN`, `INTEGRATED_TICK`, and `REGION_WRITE` are protected; only `STREAM`, `MESH`, `PROTO_SAVE`, and `CHUNK_DECODE` demote to priority `20` (`45/45` host C checks PASS).
  2. **P2-T7 Spike Attribution (`tools/phase2_spike_analyze.py`)**: `4,622` playing frames = `31.8%` `<= 16.7 ms`, `47.0%` `16.7–33.4 ms`, `21.2%` `> 33.4 ms`; `world_update=589.9 ms` stall + streaming bursts + sustained `33.5 ms` CPU/GPU contention windows + `invalid_game_steps=1267` telemetry mismatch identified.
  3. **Grouped Solid Draw Cache (`gx2-grouped-solid-cache.enable`, default-off)**: Reuses per-output sorted `VisibleSolidDraw` slice on unchanged `sections_epoch`, `visgraph_epoch`, and `Frame` VisGraph inputs (`3/3` Rust tests PASS, Cemu `p3-grouped-solid-cache` FULL PASS).
  4. **Loader `160-2200` Reconciliation & Bootable `phase3-opt2`**: `phase2_code_heap_audit.py` calibrated to `phase2-oz` vs `phase2-opt2` (`usb_mic` failure). Guarding `loading_window.rs:376` (`run_dedicated`) with `#[cfg(not(target_os = "cafe"))]` frees `~386 KiB` `.text`, allowing **`phase3-opt2`** (`glam`, `horizon-terrain-data`, `horizon-wiiu-gx2-terrain`, `horizon-wiiu-loading-host` @ `opt-level=2`) to fit **`215.38 KiB` below `phase2-oz`** (`+657,664 B` above `usb_mic` failure).
  5. **Both-Output MEM1 (`gx2-mem1-all-cbdb.enable`, default-off)**: Places TV (`9,400,320 B`) + GamePad (`1,978,368 B`) in MEM1 with atomic rollback and `2,129,900 B` (`2.031 MiB > 1.50 MiB` reserve) remaining (`8/8` C + `6/6` Rust tests PASS; Cemu in-game receipts PASS).
  6. **Overlap `defer_flip` (`gx2-overlap-defer-flip.enable`, default-off)**: Targets the `2.149 ms` `wait_flip_ms` pre-TV wait (`loading_host.c`), emitting `defer_flip=1` receipts cleanly in Cemu.
  7. **Conservative VisGraph Regression Suite**: `29/29` Rust host tests PASS in `wiiu/diagnostics/visgraph-conservative-probe/`.

## 2. Native Packages (`C:\dev\personal\MCHorizonWiiU-artifacts\antigravity-phase3-20261206\builds\`)

- **`phase3-oz`**: RPX `5542960fce2bc4fe7d0f4383637183169fa96ff549f1af112a08c91c467f4adf`, WUHB `bd7e6db61a660c7520710f5241fbe07c40f39b0c28b37ab0329068bc9ff5806b`
- **`phase3-opt2`**: RPX `b5640b698bf6240f72c4d808b776e7deaf54d4ce54cd637092e2f2da145f63ef`, WUHB `04afb327c20339b1cfba81b2a73b1ffb1252fb8718eae7f259cbeff44b7dd74f`

**SD Card Note**: `G:\wiiu\apps\HorizonWiiU\` was NOT modified during offline Phase 3 work and still holds `phase2-oz` (`26fd6736...`) + `HorizonWiiU.wuhb.rc70-pre-quad-20261204` (`b97e7de1...`). When starting supervised physical tests `P3-T1`–`P3-T7`, back up `phase2-oz` as `HorizonWiiU.wuhb.phase2-oz-20261206` before copying `phase3-oz` or `phase3-opt2` onto the SD card.
