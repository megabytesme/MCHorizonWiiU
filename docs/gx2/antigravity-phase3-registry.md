# Antigravity Phase 3 Native Performance Task Registry

- **Repo branch**: `antigravity/native-performance-phase3` (branched from `antigravity/native-performance-phase2` @ `9cc1e9aa23cce4ddcc9e71baf3ab45b47656e5b2`)
- **Worktree**: `C:\dev\personal\MCHorizonWiiU-antigravity`
- **WSL Native Source**: `/var/tmp/antigravity-phase3-20261206/source` (reconstructed cleanly from `d10f35b` via `tools/apply_antigravity_patches.sh`, verified zero diff vs `/var/tmp/antigravity-phase2-20261205/source`)
- **Toolchain**: Cafe 1.1.1 (`/var/tmp/mchorizon-rc70-toolchain-1.1.1/environment.sh`)
- **Artifacts**: `C:\dev\personal\MCHorizonWiiU-artifacts\antigravity-phase3-20261206\`

## Preserved Remote Branch Identities (`origin`)

| Branch | Verified Remote Commit (`origin`) | Notes |
|---|---|---|
| `main` | `2d420f904776b1b7cfc732a15dab47fd6f9abb29` | Canonical baseline (untouched) |
| `antigravity/native-performance-phase1` | `aa2dcbcfb88f5db943f3f15dca02ce1efe7e7e93` | Phase 1 checkpoint (`23.877` paired/s + `HorizonReZ`) |
| `antigravity/native-performance-phase2` | `9cc1e9aa23cce4ddcc9e71baf3ab45b47656e5b2` | Phase 2 checkpoint (`48.188` paired/s `P2-T7`, handover `96511759d`, plus `04` patch duplicate-hunk fix `9cc1e9aa2`) |
| `antigravity/native-performance-phase3` | *(active)* | Phase 3 development branch (`60 FPS` & beyond) |

## Phase 2 Provisional Baseline (`P2-T7`, `phase2-oz`)

- **Package**: `HorizonWiiU.wuhb` SHA-256 `26fd6736ee51211ed24cb019f11e04a2f8813fa5f8c65a4f01afb613c69c9f73`, `HorizonWiiU.rpx` SHA-256 `9f7247b49efd4c0587f1b274082f6bb0a5a6cbca36f942a7184caa3e5d9935f6`.
- **Markers**: `gx2-profile.enable` (`4`), `gx2-screen-overlays.enable`, `gx2-grouped-opaque.enable`, `gx2-tiled-atlas.enable`, `gx2-visgraph-cull.enable`, `gx2-world-setup-flush.enable`, `gx2-tv-post-submit-flush.enable`, `gx2-core-pin.enable`, `gx2-rez-terrain.enable`, `gx2-frame-overlap.enable`, `gx2-mem1-tv-cbdb.enable`.
- **Results**: `48.188` paired/s (`72.321 s`, `3,485` pairs, `20.752 ms` avg, `16.89 ms` P50, `34.18 ms` P95, `39.03 ms` P99, `19.994 TPS`, `11.997 ms` GX2 27 MHz GPU interval, `5.432 ms` `gx2_wait`, `0x0` omitted passes, `bulk_free=234880920`, `save_barrier_ok=true`).

## Phase 3 Workstream Ownership

| Workstream | Worker | Model | Owned Scope |
|---|---|---|---|
| **A — CPU Scheduling & Spike Stability** | `worker-a` | Gemini 4 Hydrogen (Medium) | `wiiu/loading_host/worker_schedule.{c,h}`, `tools/phase2_spike_analyze.py`, worker-nice policy fix + host tests, spike attribution, bounded CPU `redraw`/`submit` reductions |
| **B — Loader Budget & Bootable `opt-level=2`** | `worker-b` | Gemini 4 Carbon (High) | `tools/phase2_code_heap_audit.py`, `tools/test_phase2_code_heap_audit.py`, `patches/antigravity-phase3/*cargo*opt2*`, `160-2200` reconciliation, per-crate `.text` audit, PPC codegen inspection |
| **C — Both-Output MEM1, Overlap & VisGraph** | `worker-c` | Gemini 4 Neon (Medium) | `wiiu/loading_host/world_scale.{c,h,rs}`, `wiiu/diagnostics/gx2-mem1-probe/*`, `wiiu/loading_host/loading_host.c` overlap wait audit, `wiiu/loading_host/cave_visibility.rs` / `occlusion.rs` conservative VisGraph fixtures |
| **Verifier — Adversarial Read-Only Audit** | `verifier` | Gemini 4 Neon (High) | Read-only verification of source reconstruction, host tests, code-heap math, MEM1 proofs, worker-priority policy, overlap invariants, Cemu receipts |
