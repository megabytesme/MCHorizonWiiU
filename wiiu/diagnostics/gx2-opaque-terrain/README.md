# Opaque terrain shader with screen effects

`rc70-opaque-marker.patch` makes the existing opaque-only shader selectable by
`gx2-opaque-terrain.enable` when the profile marker contains plain `4`. This
lets the existing `gx2-screen-overlays.enable` path operate in both control
and trial. The old `4o` selection remains available. With the new marker absent,
plain `4` continues to select the ordinary terrain shader.

An isolated native relink applied this patch to source tree
`293a3bad42e94d04ba4181d8e5db34fc665596d2`, producing tree
`e2aacc34f819f424c192e14da5d50fe9bd3c5924`. It reused the immutable Rust
archive from the guarded HiZ candidate; the unrelated packed-atlas and HiZ
paths were left disabled in these runs. The RPX SHA-256 is
`a390117dc8f9e7b6331e9dc3ca76c74bc3a0e0ba487d5867b2b636c7d835e6a8`,
and the WUHB SHA-256 is
`588d3b86b4203597a0b6df60d2533c0c9624c52d398496a2c9ac0904dc6e10bb`.
The WUHB contains the exact RPX once and the code-heap check passed. This is
an experimental relink, not an independently reproducible release build.

Fresh same-package multicore Cemu lifecycles with screen effects enabled and
the new marker off and on used identical 38-entry input inventories. Both
reached terrain on both outputs, moved, saved and exited. The trial reported
the opaque shader requested and ready; both reported screen-effects submission
on both outputs. The logs do not independently prove opaque-only draws.

The initial control and trial screenshots differ in 35,851 TV and 7,835
GamePad pixels; after a 30-second dwell they differ in 23,289 and 4,965 pixels.
These were separate live runs and do not freeze geometry, lighting or scene
time, so the difference cannot be attributed to the shader. They also do not
establish parity. No physical performance or correctness claim is made.
Build inputs, package, logs, profiles and screenshots are mirrored under
`opaque-marker-candidate-20261204`. Keep the marker off until a controlled
same-state comparison and actual draw activation are established.

`rc70-opaque-draw-receipt.patch` adds at most one receipt per distinct target
width after submitting an opaque-only section draw. The source tree becomes
`3fead04c1a524356292516099e265b5f44b9ff6d`. An isolated native relink produced
RPX `b1de2d06852d4ac1650186b80e683e9dfe8721ee326ade1c6c0d7309e3fb3810`
and WUHB `f93b3f593eab43d23341ca9f9e4ef5123f13e00813ec99ce577cd8cb45661ede`;
the RPX is embedded once and passes the code-heap check. In Cemu, the trial
submitted opaque-shader draws at 1440×809 and 641×360 while screen effects
were also submitted on both outputs; it moved, saved and exited. This proves
submission in that emulator run, not hardware execution or image parity. The
package and receipt are mirrored under `opaque-draw-receipt-candidate-20261204`.

`fixture.c` compares the exact stock and opaque-only programs on fixed
synthetic opaque geometry, with duplicate-stock controls, two atlas phases,
perspective and affine projections, and distinct TV and GamePad targets. It
also deliberately applies the opaque-only program to cutout geometry; that
negative control must differ over at least one tenth of each output. Build it
against the assembled RC70 terrain source with `build.sh SOURCE NEW_DIRECTORY`.
The RPX SHA-256 is
`d8074db28c84d1490b4f363fe79c4ba4ad4654e350cc1e28597ccd2c7c0ef80d`.
Cemu interpreter on Vulkan and OpenGL each passed all 24 full-output records.
Opaque comparisons had zero RGBA differences; the wrong-material controls
changed at least 50,180 pixels per output. This constrains the tested synthetic
cases; it does not freeze or explain the differing gameplay screenshots, nor
does it qualify the shader on Wii U. The RPX and logs are mirrored under
`opaque-parity-fixture-20261204`.
The fixture uses the older readback fence and is intended for Cemu only;
do not treat it as a physical test without updating that fence.

## Ordered mixed-section experiment

`ordered_runs.rs` partitions the original quad stream into at most 16
contiguous material runs. A quad receives the opaque shader only if all four
vertices carry the opaque flag. Invalid or more fragmented streams fall back
to the ordinary draw; no quad is moved. `rc70-ordered-opaque-runs.patch`
integrates this behind `gx2-opaque-runs.enable` and the separately selected
opaque shader. Its resident metadata participates in the checked memory budget.
The patched source tree is `2146ec10b7f8f21ddedb23ab375b343ecfcf2050`, on
top of the draw-receipt candidate above. Cafe target `cargo check` and a full
native build passed; no physical speed result is available.

`build.sh SOURCE NEW_DIRECTORY ordered` builds a fixed mixed-section fixture.
It compares an unsplit stock draw to the ordered shader runs, and includes
wrong-shader and reversed equal-depth order controls. RPX SHA-256 is
`b4752154c17075a7f1dcc31aa548dfe9c35ec05282df970002ab9e401c8f8c9d`.
The exact RPX passed all 20 full-output checks in Cemu Vulkan and OpenGL:
ordered runs matched stock; each deliberate fault changed pixels. This does
not prove live-game parity or a speedup. Fixture and emulator logs are
mirrored under `ordered-opaque-parity-20261204`. Those historical runs used
the older readback fence and are not qualified for hardware.

The shared readback helper now uses the corrected Re-Z completion marker and
guarded teardown. A rebuilt ordered fixture RPX
`49875f6282ccd4e5d43e02734f1b050e64bcbc42b53a2cfab68e6e648edc96c3`
passed all 20 ordered/cutout and negative-control records in Cemu Vulkan.
The same shared helper passed the Re-Z host fault-injection checks. These
checks do not establish physical behavior; logs and RPXs are mirrored under
`shared-readback-fence-20261204`.

The full opt-in native candidate passed the builder's package and code-heap
verification. Its RPX SHA-256 is
`11f6f131ed0b4fc8eb5da9bcd9fa6b65d4a04de3c79f55edf06f41f19d0af477`; its
WUHB SHA-256 is
`86d8b0e80303c8faf8226c4fd467da930a58006407c94ed071e915b5ed059e4b`.
Same-package multicore Cemu runs with opaque shading and screen effects enabled
used identical 38-entry input inventories; only the ordered-run marker differed.
Both drew terrain on both displays, moved, saved and recovered the bulk heap.
The trial reported a mixed section on each output with three runs and 1,842
opaque indices. Initial screenshots differed in 18,853 TV and 4,210 GamePad
pixels; after the dwell they differed in 20,696 and 4,615 pixels. These live
runs do not freeze streaming or scene time, so they neither establish parity
nor identify the source of differences. Matching section counts alone also do
not establish identical work: the 215-section cohorts differed by 48 indices.
No speedup is claimed. Package, source recipe, logs, profiles and screenshots
are mirrored under `ordered-opaque-candidate-20261204`.

### Ordered-run coverage and submission census

The separately marked `rc70-ordered-census.patch` counts submitted solid
quads and indexed packets by output. This instrumentation adds CPU work and
logging, so its timings are not performance results. A native relink using
the unchanged ordered-run Rust archive produced RPX SHA-256
`d13371b0db02334d603abef0605db56dd7c08e66970dafcae0472f737d2d9307`
and WUHB SHA-256
`84b663029e1e44398d528e0cf53b7c9c0b006c00d16361ecbad6a379833117a1`.
The WUHB contains the exact RPX, and the code-heap inspection passed.

Same-package Cemu control and ordered runs used identical input inventories,
screen effects and opaque shading, with only the ordered marker differing.
Both reached 101 sections per output, moved, saved and recovered the heap;
the trial reported ordered runs on both outputs. During the stationary
interval, the control counted 41,237,873 solid quads and 113,152 packets per
output, with 25.93% of quads using the opaque shader. The trial counted
36,714,462 quads and 381,952 packets per output, with 88.03% opaque. That is
approximately 3.8 times as many packets per quad. Counts span cumulative
report boundaries and the live scenes are not identical, so these figures
indicate a substantial submission tradeoff rather than a matched speed test.
Actual hardware speed and live-game pixel parity remain unqualified. The
diagnostic package, build record, logs and analysis are mirrored under
`ordered-opaque-census-20261204`; it is not the gameplay candidate.

### Bounded longest-span planner

`largest_opaque_run.rs` and `rc70-largest-opaque-run.patch` stage an
independently selected variant on top of the ordered census source. It chooses
the longest contiguous run of quads whose four vertices all carry the opaque
flag, sending all other quads through the stock shader. Original order is
preserved and there are at most three runs per section. The candidate requires
both existing opaque/ordered markers and `gx2-opaque-largest.enable`. The
standalone host test checks all 65,536 four-quad vertex-flag patterns, invalid
sizes and a heavily fragmented stream. The patch applies cleanly to the census
source. Host correctness and this bound do not prove native gameplay parity or
performance. The diagnostic native build completed with RPX SHA-256
`ed83d3e8ab527716e4f32066aa7c8a5cee90e8c6f8eae0c298b1ca1c6c0c1d24`
and WUHB SHA-256
`2e5283df07ec50a65a98d8a8317873af05894331afedc5175d4434c7e1b0e3bd`.
Code-heap and embedded-RPX checks passed; exact-package Cemu and hardware
qualification remain pending. Inputs and evidence are mirrored under
`bounded-opaque-span-20261204`.
