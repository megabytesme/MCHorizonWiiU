# Phase 4 Experimental Performance Registry

- **Branch**: `antigravity/performance-phase4` (branched from integrated `main` @ `ad25a0041`)
- **Experimental Candidate Build**: `phase4-experimental`
  - `HorizonWiiUExperimental.rpx`: `f6563a81b6c60201e73aa41ef45197b762d230ccdd3245f9a763702a3ab13a54`
  - `HorizonWiiUExperimental.wuhb`: `bd34008b907b6f1acb052848167a240df44a051286a9d0b3049332bb1105c07d`
  - Code-heap audit (`tools/phase2_code_heap_audit.py`): `passes_headroom_gate=true`, `true_physical_headroom_kib=281.62` (`+288,384 B` below `phase2-oz`, `+725,504 B` above `usb_mic` ceiling)

## 1. Phase 4 Changes

| Patch / Commit | Change | Host Tests | Cemu Qualification (`p4v1`, `gx2-worker-nice.enable`, `gx2-mem1-all-cbdb.enable`, `gx2-overlap-defer-flip.enable`) |
|---|---|---|---|
| `01-adaptive-worker-nice.patch` (`3c459d39e`, `d88ce78f0`) | Readiness-aware adaptive `worker-nice`: keeps `STREAM`/`MESH`/`PROTO_SAVE`/`CHUNK_DECODE` at priority `16` during cold spawn/loading (`settled == false`), demotes to `20` after `120` drawn terrain frames (`settled == true`) via fast `OSGetThreadPriority` check (no TLS relocation), restores `16` on reload/title. `MAIN`, `INTEGRATED_TICK`, `REGION_WRITE` always protected. | `worker-schedule-test` 53/53 PASS, PPC `-Werror` OK | **Cold-spawn timeout RESOLVED**: `stage=spawn` (`540.5 s`, `116` cols) & `stage=village` (`334.9 s`, `110` cols) completed; `settled=0` clean reset on exit; `omitted_passes=0x0`; `retired_and_freed` (`slots=0xf`); `bulk_free=234880920`; `procui.closed`; `coreinit.exit(0)` |
| `02-cpu-redraw-and-wait-opt.patch` (`94bd62335`) | `GroupedSolidCache` capacity reuse (`draws.clear()` instead of `None` reallocation) + Phase 1 CPU overlap prep (`cpu_overlap_prep`, default on, `gx2-cpu-overlap-prep.disable` override) moving `target_viewports()`, `fog_uniform()`, and `tv_projection` before `horizon_loading_host_retire_overlap`. | `grouped_solid_cache` 4/4 PASS | Active in `p4v1` with bit-identical distinct TV (`1920x1080`) + GamePad (`854x480`) PNGs and zero sync faults |

## 2. Prepared Physical Ablation Switches (`G:\wiiu\apps\HorizonWiiUExperimental\`)

Enabled on the experimental SD install for physical Wii U A/B testing against primary `HorizonWiiU`:
- `gx2-worker-nice.enable=1` (readiness-aware adaptive worker priority)
- `gx2-mem1-all-cbdb.enable=1` (both TV + GamePad color/depth in MEM1)
- `gx2-overlap-defer-flip.enable=1` (deferred flip overlap)
- Ablation toggles: rename/remove any `.enable` marker, or add `gx2-cpu-overlap-prep.disable` to isolate Phase 4 CPU overlap prep.
