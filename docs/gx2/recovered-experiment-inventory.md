# Recovered RC 61–70 GX2 experiment inventory

This index condenses the committed RC 61–70 qualification records and the
physical queue. Each RC is a distinct candidate with its own source tree,
recipe and package identity. RC 61 is the baseline for the queued four-arm
presentation sweep; RC 70 is a later renderer and gameplay line. Results from
one candidate do not qualify another. See each linked qualification for full
hashes, receipts, fixtures and caveats.

## Candidate experiments

| Candidate | Compiled change and runtime gate | Cemu evidence and limits | Physical status |
| --- | --- | --- | --- |
| [RC 61](rc61-qualification.md) | Guarded GamePad terrain-entry drain omission is selected by `gx2-grouped-drc-no-entry-drain.enable`; grouped HUD and near-fog paths remain separately marked. Near fog is opt-in via `gx2-near-fog.enable`. | Same-RPX grouped control/trial completed movement, save and 60-second dwells; both reached 163 sections. Complete matched rows reduced median terrain-entry wait from 2.1569 to 0.1671 ms, with terminal retirement essentially unchanged. Near-fog fixture matched both displays; hosted Cemu admitted about 2% of settled solid indices at 124 sections. These are emulator results. | Queue prioritizes four same-WUHB arms: stock, bounded HUD lanes, grouped HUD, grouped plus GamePad overlap. Each uses the same fixed-75% 174-section pose, two settled 60-second windows and separate lifecycle checks. No physical performance result is recorded here. |
| [RC 62](rc62-qualification.md) | Signed terrain atlas-cell upload is opt-in with `gx2-atlas-cells.enable`. The solid-draw census is passive and must stay outside pacing windows. | Atlas fixture matched RGBA bytes across both outputs and negative controls; marked shader loaded in ordinary Cemu play. Census estimated reuse in 1,804/2,153 eligible pairs per view, but did not record or replay lists. Native shader/upload cost and physical pose remain unqualified. | Queue requires same-WUHB atlas A/B at saved pose. Run census separately at pose and bounded traversal; it is not a timing treatment. |
| [RC 63](rc63-qualification.md) | Prepared solid-frustum rejection is default-off (`gx2-prepared-solid-frustum.enable`). DRS recovery and mesh-completion changes have host controls; model-bake sampling is separately marked. | Cemu lifecycle passed, but same-pose terrain differed: 48 indices and 114 block states in matched data; trial solid CPU stages were slower. Keep frustum default-off. DRS allocation recovery and model-bake results are host/Cemu evidence only. | Queue defers frustum until after presentation and geometry comparisons. Physical DRS allocation recovery and startup attribution remain open. |
| [RC 64](rc64-qualification.md) | Adds a boat depth-only mask after entities and before translucent terrain. Separate `worldgen-load-profile.enable` and `gx2-server-pump-profile.enable` markers gather attribution; keep them out of timing arms. | Deterministic Cemu boat/no-boat scenes verified interior water-to-wood mask pixels on both outputs, unchanged surrounding water, save, audio and heap recovery. The Village load probe ran; pump probe produced no complete window. | Boat scene still needs its staged physical check. Village, generator load and server-pump measurements remain separate from the primary saved-view run. |
| [RC 65](rc65-qualification.md) | Adds a validated fast path for prepared ASCII registry state rows; nonmatching or malformed input falls back to the existing NBT reader. `gx2-present-deadlines.enable` is a bounded observation marker, not a timing-path modification. | Host controls retained all 35,723 state identities. One matched Cemu cold run reached the first frame 2.913 s sooner, but the record explicitly says ordinary timing variation is unresolved. The deadline probe joined 32 records; emulator refresh/flip clocks were aliased. | Physical cold/warm loading and a section-gated 174-section deadline sample remain queued. |
| [RC 66](rc66-qualification.md) | Optional per-output solid display lists use `gx2-solid-list-replay.enable`, exact view keys and positive retirement before reuse. | Same-RPX Cemu stock/replay lifecycle passed; output captures were byte-identical within each display. Warm lists appeared in 1,537/1,680 paired frames on both outputs. Matched cohorts showed much lower Cemu solid CPU stages, but scanout timing, native cadence and moving-view benefit were not established. | Queue replay only after the native recorder guard and hosted lifecycle are qualified; exercise Home/foreground recovery. Keep replay out of the first compact sweep until then. |
| [RC 67](rc67-qualification.md) | Prepared terrain lookups are host-measured. The deadline observer accepts a literal section-count gate (for example `174`) through `gx2-present-deadlines.enable`; unmarked frames add no polling. | Cemu negative control at 163 sections emitted no rows. Positive marker `210` yielded 32 exact sequence/clock joins on both views and passed save/audio/heap recovery. Cemu had no independent refresh observations. | Queue stages literal `174` after the compact same-build sweep. Physical observations are needed to interpret refreshes and automatic DRS pressure. |
| [RC 68](rc68-qualification.md) | The centered-light shader is opt-in with `gx2-centered-light.enable`; it selects its compatible shader and light encoding together. Replay gains bounded coverage reporting and still requires ordinary stock-pair retirement before reuse. CPU tick/pump markers are separate attribution runs. | Cemu replay and centered-light arms passed 60-second lifecycle checks; centered-light scanouts were byte-identical to stock. Replay was warm on both outputs for 1,537/1,680 frames. These establish Cemu correctness/coverage, not physical performance. | Centered-light physical timing, replay benefit, foreground behavior and server-pump sampling remain open. Queue keeps markers separate from the main saved-view timing window. |
| [RC 69](rc69-qualification.md) | Adds compact 24-byte and 20-byte terrain formats and guarded solid-list replay; optional renderer paths remain independently selectable. | Four offline arms used the same RPX and fixed-75% saved world. All passed 60-second dwells and stationary captures matched stock byte-for-byte within each display. The 20-byte format saved 1,274,032 payload bytes against 24-byte at the same 318,508 vertices. Replay Cemu coverage and CPU stages improved in a matched cohort; throughput and foreground behavior remain unmeasured on hardware. | Queue permits RC 69 replay as a rollback comparison. Primary acceptance is still the independent 174-section reference, not a compact-format or replay run. |
| [RC 70](rc70-qualification.md) | Newer candidate adds nested paired client-tick attribution, opt-in collision-geometry reuse, compact-fetch accounting in stock GX2 builds and a cheaper saturated-queue readiness check. Keep collision and renderer experiments separately selectable. | Stock fixed-75% Cemu run reached 100 sections per display, completed a 60-second dwell, movement, save, audio and normal exit, then recovered all 234,880,920 GX2 bulk bytes. This is a lifecycle control, not a measured physical speedup. | Fixed-75% performance remains open. Queue calls for a fresh stock control on RC 70, then separately repeats the winning RC 61 presentation arm, compares compact formats, replay and centered-light shader. |

## Controls and gates

The primary physical acceptance workload remains the saved 174-section pose:
stock Full Performance, fixed 75%, DRS off, render distance 6, simulation
distance 5, independent TV and GamePad world draws, and at least two settled
60-second windows per arm. Keep screenshots outside timing windows. Record
package identity, actual marker admission, both displays' frame intervals,
coverage, save/reopen, audio, foreground recovery and GX2 heap recovery.
Use same-package controls wherever possible; leave attribution markers out of
the cadence run. See the [physical qualification order](post-rc35-queue.md).

The recorded RC70 nightly recipe enables both Rust and native HUD-lanes
code. Runtime markers, positive admission and retirement evidence are still
required before counting an RC61-style treatment as tested on this package.
See the [recovery checkpoint](recovery-2026-12-03.md).

The queue separates experiments with different purposes: gameplay cadence,
correctness probes, cold/warm loading, Village traversal, automatic DRS,
publication timing and foreground lifecycle. A successful Cemu dwell, parity
fixture or CPU-stage reduction does not satisfy the physical cadence gate.

## Rejected or held approaches

- Earlier grouped HUD arms failed Cemu arena destruction. RC 60 supersedes
  those arms; use the corrected RC 60 control and early-requested packages
  before the RC 61 comparison.
- Keep the RC 63 prepared-frustum path default-off: matched Cemu data changed
  terrain and its solid CPU stages were slower. The queue places it after
  presentation and geometry comparisons.
- Hold the `4b` and `4r` culling variants from physical timing pending output
  parity. Cemu showed missing terrain in both displays and an additional
  changed strip; the reduced index count came with higher host submit time.
- The gutter, compact atlas remap and existing culling variants remain held
  for visual parity. Automatic quads join the matrix only after a verified
  opt-in gameplay build and a successful standalone Wii U primitive check.
- Keep passive observers and serial writes outside measured windows. Treat
  unresolved display-list retirement as a failed trial and preserve referenced
  resource ownership until retirement is proven.

These are status notes from the [RC 61–70 records](rc61-qualification.md),
the [post-RC 35 engineering queue](post-rc35-queue.md) and linked qualification
pages. They do not identify an unrecorded capture with a build or add results
beyond those records.
