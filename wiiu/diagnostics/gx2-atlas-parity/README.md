# GX2 atlas shader parity

This standalone title compares the stock terrain pixel shader, the
packed-only shader with the stock clamp, and the gutter shader. It uses
the assembled RC68 GX2 terrain backend and the exact stock RC69 terrain
GFD. The atlas has the stock 2,046×2,772 dimensions and 64-pixel cells.
All texture data and geometry are synthetic. The title reads no world.

Each case creates a fresh atlas, draws an opaque magenta and black clear,
and verifies the background sentinel in the readback. The TV and GamePad
have different projections and separate render and readback receipts.
The title reads each complete RGBA surface after its ordered copy retires.
Both shader comparisons run with cutout and overlapping translucent
geometry, with repeated UVs, a 127/128 alpha boundary, and two fixed
texture phases. The second phase uses depth-varying quads and perspective
projection for both outputs, and reverses candidate order after capturing
stock. A second stock draw exercises the same bindings as the candidates.
The wrong-sprite control verifies sensitivity to a changed texture address.

Build with the CafeGLSL and devkitPPC versions pinned by the project.

```sh
bash wiiu/diagnostics/gx2-atlas-parity/build.sh ASSEMBLED_RC68_SOURCE NEW_BUILD_DIRECTORY
```

Windows can build this title using the same assembled C backend and
generated GLSL sources. [Windows diagnostics builder](../WINDOWS.md)

Run `atlas-parity.rpx` in a disposable Cemu interpreter lab or in a
supervised console session. Require 40 distinct `GX2 atlas parity arm=`
records with `clear=1` and `result=PASS`, followed by
`GX2 atlas parity fixture result=PASS` and a normal guest exit. Arms 1–3
must have zero RGBA and alpha differences from arm 0 for every phase,
material and display. Arm 4 must change more than a tenth of each image.

The Windows standalone build produced RPX SHA-256
`ce2b681e212082217a89053734a0495ad530c0f7c8fa48f9268451fdb70a0893`.
Cemu Vulkan and OpenGL each passed all 40 records with that exact binary.
The software receipt has SHA-256
`6c071e65832a593c83cba1ea1697d28f6438b6d9a3abe9547fcc1f371f5341e7`.
This verifies the supplied cases. Native pixel parity in more general
geometry and timing on Wii U remain open.
[Terrain shader qualification](../../../docs/gx2/terrain-format-trials.md#stock-point-atlas-addressing)


## Local hosted gameplay candidate

`rc70-packed-gameplay.patch` is an opt-in local experiment, not a released
shader. It applies to RC70 tree `8fb25bfa7cf09cb45895fe56205e74a52b379312`
and yields `837cf44c516ee557ea96f9e3b4a84cfd83c27241`. The marker
`gx2-packed-atlas.enable` selects the packed-only clamped shader during
hosted packed terrain initialization. Without the marker, or when candidate
initialization fails, that path selects the ordinary shader. Centered-light
selection takes precedence. The independent generic terrain API remains
unchanged. The failure fallback has not been forced in a hosted test.

A separate Cafe 1.1.1 candidate built and passed output verification; its
embedded candidate GFD matched the fixture binary. RPX SHA-256 is
`f8e6c29fff629f2dde593941f8557681ac8edb2c37fd98ce7a809ce49132416f`
and WUHB SHA-256 is
`9701d92fc33b5651e124119f9af04ff615b8d171f8ffd1e626da282c1c81e036`.
The same RPX completed fresh multicore Cemu saved-world lifecycles with the
marker off and on, using identical input inventories. Both drew at least 100
sections per display, produced nonzero audio, moved, saved and recovered the
bulk heap. Serial confirmed shader selection in the trial and no selection in
the control. Initial gameplay screenshots matched exactly on both outputs.
After the stationary dwell, the GamePad images matched; six TV pixels differed
in a 3-by-2 region of the world image. A second fresh marker-off run exactly
matched the first control after the dwell, and a second marker-on run exactly
matched the first trial after the dwell. Both trial logs confirmed selection,
and all four labs had identical 33-entry input inventories. This is a
repeatable Cemu parity discrepancy under this fixture; it does not by itself
distinguish shader behavior from consistently different scene timing. An earlier control failed its
movement check using forward movement; the fresh paired runs used backward.

The longest consecutive 153-section, complete 75% profile cohorts were
323 control frames over 24.438 seconds (13.176 pairs/s) and 725 trial frames
over 34.643 seconds (20.899 pairs/s). These are single short emulator windows;
section counts do not prove the same complete scene, and the difference does
not establish causation or a physical speedup. The paired analysis receipt
SHA-256 is `45b002fe7e51a19a1e6fa8a867bbd1de9dca99f2534e998e5d8faa41d80d7991`.

This is Cemu evidence only. Hosted exact parity, the error fallback, Wii U
shader behavior and performance remain unqualified. In particular, no physical
speedup is claimed. Package, recipe, patch, input inventories, logs, profile
captures and screenshots are verified on C: and J: under
`rc70-atlas-shader-reproduction-20261204`.

The perspective extension built as RPX SHA-256
`cd9e28f3c5379e299bb5f396e9b0c74985f9e3f313eabddac535e5b586615ea5`.
Patched Cemu 2.6, interpreter and Vulkan, with synchronous shader compilation,
passed all 40 comparisons and the fixture. An initial run with asynchronous
shader compilation failed the affine control during shader warmup; it is not
used as a parity result. This synthetic test does not reproduce the saved-world
draw or settle the six-pixel gameplay discrepancy.

## Physical same-package comparison

The marker-off control and marker-on trial used WUHB SHA-256
`9701d92fc33b5651e124119f9af04ff615b8d171f8ffd1e626da282c1c81e036`.
Serial confirmed the packed shader was selected in the trial. The user
reported correct TV and GamePad output and normal save and exit for both.
The instance used Full Performance, fixed 75% scale, DRS off, distances 6/5,
and the minimized-only inactivity setting. Both runs sampled 215 terrain
sections per output.

The matching approximately 54.8-second windows at session times 115689–168479
ms (control) and 115361–168150 ms (trial) measured 16.489 and 17.162 paired
submissions per second, respectively. These are not complete-pass measurements:
the screen-effects bit `0x200` was omitted, and 902/904 and 941/941 paired
submissions were partial. The runs uploaded 4 and 8 sections respectively;
equal sampled section counts do not establish identical workloads. The roughly
4.1% difference is exploratory and does not establish a physical speedup or
qualify the shader. The control had a separate 46.7-second complete-pass window
at 16.238 paired submissions per second, but the trial has no corresponding
complete-pass window at the same sampled section count. The six-pixel Cemu
discrepancy remains unresolved. Captures, profiles and reports are mirrored on
C: and J: under `physical-2026-12-04-atlas-control` and
`physical-2026-12-04-atlas-trial`. The previously verified RC70 package was
restored and the marker removed after the trial.
