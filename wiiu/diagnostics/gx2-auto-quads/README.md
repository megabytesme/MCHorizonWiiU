# GX2 automatic-index terrain quads

This standalone title compares the stock indexed triangle draws with
GX2's automatic-index quad primitive. Both modes draw the same resident
terrain vertices with the same stock shader, shader inputs, material,
winding, order and retirement. TV and GamePad use separate projections,
depth targets and explicit color readbacks. The test draws synthetic
geometry and opens no save.

The scene includes nonplanar and partially clipped quads, repeated
terrain UVs, varying light, the alpha 127/128 threshold and a trailing
depth witness. The first view pair crosses the 65,536-vertex batch
boundary with culling disabled. The second starts at that offset with
culling enabled. Every case draws an independently checked opaque
clear before the terrain.

| Arm | Expected result |
| --- | --- |
| 5 | Retain both cold stock readbacks before establishing a reference. |
| 0 | Capture separate indexed RGBA references for TV and GamePad. |
| 1 | Repeat the same indexed draw. Each RGBA byte matches its reference. |
| 2 | Draw automatic-index quads. Each RGBA byte matches its reference. |
| 3 | Change the triangle diagonal. Each image must differ. |
| 4 | Suppress terrain depth writes. The trailing depth witness must differ. |

## Build and verify

Use the pinned CafeGLSL and devkitPPC toolchains. The supplied `windows-recipe.json`
pins the exact terrain backend files from RC69 engine tree
`a569b1d884bbc6e68c4e8bb9eb4472eba88a6503`. The same input files are identical
in the staged RC70 tree `8fb25bfa7cf09cb45895fe56205e74a52b379312`.

```sh
bash wiiu/diagnostics/gx2-auto-quads/build.sh ASSEMBLED_SOURCE NEW_BUILD_DIRECTORY
```

The [Windows diagnostics builder](../WINDOWS.md) produces the RPX and packages
that exact RPX in a WUHB. From the port root with the four toolchain paths set:

```powershell
$port = (Get-Location).Path
$fixture = Join-Path $port 'wiiu/diagnostics/gx2-auto-quads'
python -B "$port/wiiu/diagnostics/build_windows_diagnostic.py" `
  --sdk-root $sdkRoot --sdk-receipt $sdkReceipt `
  --toolchain-spec "$port/catalog/toolchain-cafe-v1.1.0.json" `
  --cafeglsl $windowsCafeGlsl --recipe "$fixture/windows-recipe.json" `
  --output $newOutput --root fixture $fixture `
  --root engine "$assembledSource/wiiu/gx2_terrain" --root port $port
```

In a disposable Cemu lab or supervised console session, use the matching
standalone package and collect the complete guest log. Run
`python3 -B wiiu/diagnostics/gx2-auto-quads/verify.py SERIAL.log` on Cemu
logs. The fixture must report 22 successful output records followed by
`GX2 auto quad fixture result=PASS` and a normal guest exit. Arms 1 and 2
must match their respective reference digest. The cold control illustrates
the first-use state separately from the pixel comparison.

The Windows RPX SHA-256 is
`1c91ccf4bdb21dedec2c28a4facdbe439b0eae36025ce35a800f33d39c59516c`.
The WUHB SHA-256 is
`2ce25e47fbbda0b9495140c91e83374dd8cc37afac48c6cd6c7563f89249fe22`.
The Cemu interpreter passed all 22 records on both Vulkan and OpenGL.
OpenGL's cold TV digest differed from the warm indexed reference. The
warm indexed repeat and automatic quads matched each other exactly in
both scenes and on both displays. The Cemu receipt SHA-256 is
`8faa894967bbd5b85f1e80aa95ae3d970c208b50eeabad2824dd14ce50f0b407`.

## Logical workload accounting

| Workload | Quad draws per display | Logical indices omitted per pair | Bytes at 16 bits per index |
| --- | --- | ---: | ---: |
| First fixture scene | Two batches containing 16,392 quads total | 196,704 | 393,408 |
| Offset fixture scene | One batch containing 8 quads | 96 | 192 |
| RC38 fixed-75% physical reference | Solid subset of the measured terrain draws | At most 1,053,348 | At most 2,106,696 |

The first fixture scene uses 16,376 degenerate quads to reach the stock
batch boundary. These counts describe submitted indices and the capacity
case. The RC38 ceiling includes translucent terrain, which would retain
its sorted indices. The shared 196,608-byte quad index allocation is still
used by fallback and other native draws. The fixture measures no GX2
bandwidth, GPU time or frame rate. Native primitive assembly and a matched
physical throughput comparison remain open.

## Local RC70-source gameplay trial

`rc70-stock-terrain.patch` is a separately staged, opt-in integration trial;
it is not part of the pinned RC70 recipe. The `gx2-automatic-quads.enable`
marker requests automatic quads for eligible whole solid sections, with
indexed fallbacks and sorted translucency retained. It preserves per-output
projection and reports actual commands and omitted logical indices per view.
The patch applies to RC70 tree `8fb25bfa7cf09cb45895fe56205e74a52b379312` and
produces tree `86aa4caaffd461c1afbc59e93f313ac3be8c0d80`. Host dispatcher,
marker, fallback and counter tests passed; physical primitive assembly and
equal-depth parity still need verification.

A separately identified Cafe 1.1.1 candidate built successfully. Its RPX
SHA-256 is `3798938066df058df90feba3e42b39c75cdc54e427407693faf11060147a5d04`
and WUHB SHA-256 is
`57690768d5d0ebdfdb5545b66814f230bc12c49e7285b21a73d77df6b55b85d6`.
The builder verified package hashes and code heap. The same RPX passed fresh
Cemu multicore gameplay lifecycles with the marker off and on; input hash
inventories matched. Both runs rendered terrain on both displays, moved,
saved, produced nonzero audio and recovered the bulk heap. The trial reported
163 automatic commands and 359,526 omitted logical indices on each display
in sampled settled frames. The stationary TV and GamePad screenshots matched
their respective controls pixel for pixel. Earlier gameplay screenshots had
localized differences whose cause is not established; they are not a parity pass.

The longest contiguous fixed-75% Cemu cohorts at 163 sections per output
contained 233 control frames over 24.734 s and 316 trial frames over 22.883 s,
all complete, at 9.380 and 13.766 pairs/s respectively. These are short,
single emulator windows, not a sustained physical result or proof of a
hardware speedup. The physical 209-section instrumentation shows a large
solid-terrain elapsed interval, but cannot attribute it to index fetch or
primitive assembly. Repeated matched physical control/trial windows and
per-display pixel/depth checks are required before promotion. Verified
package, logs, captures and input receipts are retained on C: and J: under
`cafe-toolchain-reconstruction-2026-12-03/local-automatic-quads-cafe-1.1.1`.

For the physical comparison, use that same hash-verified WUHB for every arm,
with plain profile `4`, the same saved view and fixed-75%/DRS-off settings.
Run marker-off and marker-on arms in an alternating order, each with at least
60 seconds of settled, screenshot-free paired frames. Preserve the serial and
HZP files for each arm before staging the next, check that the on arm reports
automatic commands and omitted indices on both outputs, and compare only
complete frames with matching section counts and dimensions. If the default
path omits a required screen-effects pass, use the same verified
`gx2-screen-overlays.enable` setting in every arm and record that choice.
Capture images
outside timing windows and check per-display terrain, depth and equal-depth
overlaps; include a bounded camera move and normal save/exit. Record the RC70
rollback package and restore it after the experiment. If admission, matching,
visual correctness or lifecycle evidence is missing, retain the result as
unqualified rather than attributing a timing difference to the trial.


## Physical control and marker-on comparison — 4 December

Both arms used WUHB `57690768d5d0ebdfdb5545b66814f230bc12c49e7285b21a73d77df6b55b85d6`,
fixed 75%, DRS off, render distance 6, simulation distance 5, the same saved
view, the screen-effects marker and the instance's Minimized-only inactivity
setting. The user reported correct TV and GamePad visuals and normal save
and exit in both arms. The marker-on serial reported 215 automatic commands
and approximately 482,500 omitted logical indices on each output.

Forty consecutive approximately two-second serial windows per arm reported
215 sections per display, zero partial presentations and zero sampled omission
masks. Control windows `t_ms=179140–258113` contain 1,526 pairs over 80.980 s
(18.844 pairs/s); marker-on windows `t_ms=88381–167470` contain 1,290 pairs
over 81.131 s (15.900 pairs/s). Each interval reported nine section uploads,
with 1,624,064 control bytes and 1,761,088 trial bytes. These are sampled
section counts, not proof of identical geometry, scene timing or workload.
The control's frame ring rolled over before shutdown, so per-frame percentiles
for that requested interval are unavailable. The trial's longest retained
complete 215-section cohort was sequences 4344–6467, 2,124 frames over
127.272 s at 16.681 pairs/s, with frame-interval median/p95/p99
53.313/85.913/90.091 ms. A single differing-workload A/B is not proof of
causation, but it supplies no evidence for promoting the candidate.

Raw profiles, serial logs and report receipts are source-hash verified on
C: and J: under `physical-2026-12-04-quad-{control,trial}-minimized`. The
verified RC70 package was restored and both trial markers were removed.
