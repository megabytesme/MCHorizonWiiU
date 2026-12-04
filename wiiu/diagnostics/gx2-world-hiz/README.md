# RC70 scaled world HiZ trial

The source patch applies on top of the exact reconstructed RC70 tree under
`/var/tmp/mchorizon-rc70-toolchain-1.1.1/output-source-isolated/source`.
Development used copies under `/var/tmp/horizon-rc70-hiz`. The RC70
reconstruction and original SD were untouched.

An optional startup marker named `gx2-world-hiz.enable` requests paired
hierarchical Z on fixed 75% scaled world buffers. The gate rejects retry
frames, the process-wide DRS trial even outside Playing, and the MEM1 depth
path. The allocation identity includes the HiZ eligibility flag. Both attachments keep their
existing depth format, clear and rasterization state. The patch adds an
aligned auxiliary allocation to each depth attachment from the same verified
MEM2 heap. A shared budget check and post-allocation reserve check precede
publication. If either target cannot enable HiZ, both allocations are
released and the ordinary scaled pair stays available. The original native
scaler API still creates an ordinary pair for existing callers.

The host transaction test passed under GCC with AddressSanitizer and
UndefinedBehaviorSanitizer. It tests exact budget accounting, malformed
alignment, first and second allocation failures, a misaligned response,
low reserve, an ignored enable call on the second target, duplicate attach
refusal, rollback, and paired teardown/rebuild. A second host harness
compiled the exact Rust scaler with its marker path redirected into
scratch and mocked Cafe dependencies. It checked fixed 75% admission,
75% DRS rejection without the retry signal, replacement of a retained
HiZ allocation, retry and MEM1 rejection, and ordinary fallback to 100%
when scaled allocation fails. Its source is bundled separately.
The pinned Cafe build
compiled and linked the real scaler and shaders into the standalone RPX
in `/var/tmp/horizon-rc70-hiz/fixture-build-5` using the bundled fixture's
`build.sh <patched-assembled-source> <fresh-build-dir>`. RPX relocation
inspection found both GX2 HiZ imports. The WUHB embeds one exact copy of
that RPX. Full gameplay packaging and hardware results remain pending.

Pinned WUT declares the HiZ sizing and enable entry points and the native
full depth clear. The public header does not specify the hardware metadata
encoding or an independent CPU initialization protocol. The patch keeps
the full depth clear on the configured view before drawing and leaves the
allocation's metadata to GX2. The seeded-depth fixture checks that this is
sufficient on hardware. No emulator result is used as evidence of that.

## Physical fixture

Run the standalone WUHB from Aroma with serial capture. The fixture performs
scaled stock rendering on both outputs, then checks deliberate equal-depth
order and disabled-tail-depth violations. Those controls must change pixels.
It allocates a separate HiZ pair twice, fencing and releasing each generation,
and compares three complete paired captures per generation against stock.
The fixture explicitly seeds near depth, then issues the scaler's ordinary
full GX2 depth clear. Its background writes color only. Arm 10 deliberately
skips this clear and must show different pixels on both outputs. Arm 9
repeats the seeded draw with the clear and must match stock exactly.
The stock scene includes rejected cutout in front of a subsequently drawn
opaque witness, passing cutout, and
front/behind depth-tested blending.

Require nonzero TV and GamePad HiZ bytes and trial bytes higher than the stock
allocation on both rounds. Require zero pixel differences for arm 9 on
both displays in all six frames, a final `GX2 world HiZ fixture result=PASS`
and clean exit. The fixture checks correctness under actual HiZ activation
and uses no game world or saves. Cemu may omit the HiZ API and cannot
qualify Latte HiZ. No physical execution was performed while preparing
these artifacts.

A successful fixture supports proceeding to the marker-controlled
gameplay package. Match pose, resolution, visible terrain and indices,
screen-effect completion, and inactivity settings before comparing pass
intervals and complete presentation cadence. The HiZ byte receipt identifies
attachment configuration and does not measure depth rejection or performance.
