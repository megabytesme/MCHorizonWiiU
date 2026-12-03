# RC 70 recovered-package physical A/B plan

## Package and evidence boundary

Use the recovered RC 70 WUHB for every arm in this batch:

- WUHB SHA-256: `b97e7de16f8c4888927e8a8f9f3abeb8e3bf578179f727294acf47bb6f472d29`
- RPX SHA-256: `f23dd591b853624ef7fe1aa47161a629f24757c80baf71daa2942068d4f05fbe`
- Source tree: `8fb25bfa7cf09cb45895fe56205e74a52b379312`; recipe SHA-256: `300beef94b9c8ca57ce360f5be508f29dfdf71206465cd9dc2aff5524716a235`

The exact build identity and Cemu lifecycle result are recorded in
[RC 70 qualification](rc70-qualification.md). Its Cemu run is a lifecycle
control, not a physical performance result. Physical performance remains
unqualified. The recovered profile captures do not prove which package
produced them; do not attribute them to RC 70. The originals and synthetic
merge are described in [recovery](recovery-2026-12-03.md).

## Common workload

Use the RC 38 saved pose at 174 independently drawn sections per display;
fixed 75%, DRS off, render distance 6, simulation distance 5. For each arm,
capture two separate settled windows of at least 60 seconds from the same
package and scene. Require paired TV and GamePad output evidence and equal
scene coverage before comparing pacing. Keep save/reopen, audio, Home and
foreground recovery, and heap recovery in a separate lifecycle run. Keep
screenshots outside timing windows. Preserve each arm's marker inventory,
package hashes, HZP3 capture and serial log.

Queue order is stock first, then one isolated candidate at a time:

| Arm | Startup selection | Admission evidence required |
| --- | --- | --- |
| Stock control | `gx2-profile.enable` contains byte `4`; no trial markers | Paired baseline draws, coverage, cadence and tails |
| Half-position terrain (24-byte) | Stock plus `gx2-half-position.enable` | `gx2_compact_draw_coverage.py ... --stride 24 --exact-sections 174`; require positive draws and indices for both outputs |
| Compact terrain (20-byte) | Stock plus `gx2-half-position.enable` and `gx2-half20-light.enable` | Same reducer with `--stride 20`; require positive paired draws and indices and the `half20 solid terrain shader ready` serial message |
| Recorded solid replay | Stock plus `gx2-solid-list-replay.enable` | `gx2_solid_replay_coverage.py ... --sections 174`; require warm replay on both outputs. Direct-draw fallback is not an admitted replay result |
| Centered-light terrain shader | Stock plus `gx2-centered-light.enable` | Require `centered light active for both terrain outputs`; otherwise exclude the run |
| Opaque no-kill shader | Profile `4o`, no trial markers | Require evidence the shader loaded and opaque terrain was actually covered on both outputs; see telemetry caveat below |

The compact-format reducer checks output pairing and exact stride. The
20-byte arm requires DRS off; shader-load failure falls back to 24-byte
terrain. Both compact arms are selective and may retain stock geometry for
ineligible sections. Half20 has explicit incompatible-trial gates, so do not
combine it with replay, centered-light, grouped presentation, or other
renderer trials. Replay also needs grouped presentation, HUD lanes and
half-position disabled; patch 0263 can safely fall back to direct draws when
ordinary stock-pair retirement is unavailable.

## RC 70 feature limits and telemetry

RC 61-style HUD-lane, grouped-presentation, and grouped-overlap arms are
compiled into this recovered build according to the recorded nightly recipe:
the builder enables the native switch and screen overlays transitively enable
the Rust lanes feature. Verify runtime gates and positive admission before
timing. The recipe's features are listed in
[`hosted-nightly-2026-11-20.json`](../../catalog/hosted-nightly-2026-11-20.json),
and the recovery record documents this limitation.

The builder's RC 70 environment does not set
`HORIZON_WIIU_PROFILE_GX2=1`, so do not assume the periodic GX2 profile timers
or `opaque_shader_indices` are present. Patch 0268 moved compact draw sampling
outside that profiling switch; use its paired stride telemetry for compact
admission. For `4o`, confirm an actual shader-active/coverage signal in the
serial output before accepting an arm; if no adequate signal exists, report
the performance window as unqualified and prepare a verified instrumented
package for a later run.

The primary queue's `compact_first_physical_sweep` references RC 61. RC 61's
WUHB was not recovered, so this document substitutes only the same-package
RC 70 comparisons above; it does not claim equivalence to the RC 61 treatments.
No device markers have been changed and no physical results are recorded.

## Source references

- [Consolidated follow-up queue](post-rc35-queue.md#consolidated-follow-up-deployment)
- [Recovered experiment inventory](recovered-experiment-inventory.md)
- [RC 70 package qualification](rc70-qualification.md)
- [Recovery checkpoint and capture analysis](recovery-2026-12-03.md)
- Patch 0262: `patches/0a875da91dbb0fdcb7ba8c42c11341aa229af51a/0262-render-exact-20-byte-native-terrain-vertices-on-demand.patch`
- Patch 0263: `patches/0a875da91dbb0fdcb7ba8c42c11341aa229af51a/0263-confirm-stock-GX2-retirement-before-replay.patch`
- Patch 0268: `patches/0a875da91dbb0fdcb7ba8c42c11341aa229af51a/0268-sample-compact-draws-in-stock-gx2-builds.patch`
