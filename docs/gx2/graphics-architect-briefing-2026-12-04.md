# Independent graphics architecture review: Wii U single player

Review this project without assuming that the current experiments identify the
true bottleneck. The target is sustained physical 60 FPS or better with
independently rendered TV and GamePad, stock Full Performance quality and
correct world state. Current physical stationary paired submission rates are
approximately 18/s at 75% render scale and 205 sections per display. Historical
RC38 attained approximately 20/s in a different 174-section view. These are
not interchangeable workloads, and paired submissions are not necessarily
unique display flips. Screen-effects omission affected many earlier samples.

The physical GPU-cycle instrumentation, at 209 sections per output, measured
median world setup of 6.598 ms TV / 4.098 ms GamePad and solid terrain of
19.384 / 8.207 ms. These are command-stream intervals that can include GPU
starvation and CPU submission; do not treat them as isolated GPU execution.
The same run's individual pass breakdown and constraints are in
[physical-2026-12-03-compact.md](physical-2026-12-03-compact.md). Propose
experiments that distinguish useful GPU work from bubbles, synchronization,
CPU submission and presentation, and that measure the entire frame.

What is established and what is not:

- Stock vs 24-byte vs 20-byte terrain yielded 17.782 / 17.623 / 17.905
  physical pairs/s in one non-identical, partly incomplete-pass cohort. No
  meaningful compact-format speedup is established.
- Auto-quads yielded 18.844 vs 15.900 physical pairs/s in a 215-section
  comparison; defer. Axis/backface culling reduced indices but removed visible
  terrain. Conservative prepared frustum logic passed host parity but worsened
  measured Cemu stage times.
- Opaque-only shading can eliminate discard for verified opaque quads. Cemu
  confirms actual draws on both displays and fixed-scene tests pass, but
  separate live images differ and cannot prove parity. Splitting all mixed
  sections raised the opaque fraction from 26% to 88% in instrumented Cemu
  windows at approximately 3.8× packets per quad; scenes were not identical.
  A new capped three-run planner is host-verified but has no physical result.
- Packed-atlas shading has a six-TV-pixel Cemu live discrepancy; its physical
  exploratory arms had incomplete passes and differing uploads. No qualified
  speedup. The independently rendered GamePad matched in that comparison.
- A corrected standalone Re-Z depth scheduling fixture has Cemu visual parity
  but no physical result; an earlier physical run failed its own readback
  fence before testing Re-Z. The GPU timestamp model and corrected marker are
  detailed in `wiiu/diagnostics/gx2-rez/README.md`.
- Direct TV and GamePad looked correct with grouped/overlap paths. A black
  HDMI input through a Blackmagic capture chain was not reproduced on direct
  TV. Matched sustained performance remains unmeasured.

Key constraints: preserve distinct render targets, depth/order, alpha discard,
texture wrapping, stock per-vertex fog/lighting, visual parity, CPU-visible
resource lifetimes and save integrity. Greedy merged quads can change fog
interpolation and atlas repetition. World-target context restoration after
clears has an existing correctness fix; do not remove state transitions merely
because they look redundant. No splitscreen-exclusive work yet. The security
hold is separate and remains in force.

Please independently identify (1) likely architectural bottlenecks and
counterexamples to the existing interpretation; (2) the highest-value native
GPU/CPU experiments with concrete success/failure gates; (3) ways to reduce
terrain geometry, overdraw and submission without violating the constraints;
(4) what extra hardware measurements can separate actual execution from queue
starvation; and (5) opportunities to overlap independent outputs safely. Rank
expected frame-time impact, uncertainty, engineering cost and required
correctness tests. Do not propose only synthetic benchmarks or another long
list of infrastructure tasks.

Source: canonical `C:\dev\personal\MCHorizonWiiU-canonical`, reconstructed
native tree `/var/tmp/horizon-ordered-runs-native-20261204/output/source` on
the WSL host. Start with [session handover](session-handover-2026-12-04.md),
`wiiu/diagnostics/gx2-opaque-terrain/README.md`, the Re-Z diagnostic and
[RC63 qualification](rc63-qualification.md). Artifacts and physical logs are
mirrored under `C:\dev\personal\MCHorizonWiiU-artifacts` and
`J:\dev\personal\MCHorizonWiiU-artifacts`; distinguish physical, emulator,
host-only and unverified claims. Do not access real player saves or commit
private prepared resources.
