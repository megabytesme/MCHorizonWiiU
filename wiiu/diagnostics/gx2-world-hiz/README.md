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


## First physical fixture — readback failure

The initial physical WUHB `3db545fe707137cb27f9d0e800477fafc3b2be414765d5a1cb0fecbce009a969`
failed during the stock TV readback before any HiZ pair was allocated. The
serial receipt reports `before=6 submitted=6 retired=7 complete=1` followed
by readback status 6 (`READ_COPY_FENCE`). That failure supplies no HiZ parity
or performance result. The user observed a cyan TV square and yellow GamePad
square; those colors and the different grids are intentional per-output
controls in the fixture source. The serial capture SHA-256 is
`d4291d9a8687ee096f2f63ed43289673d9f680018e90cbc9cc4b658874b35689`;
it and the user's photo are hash-verified on C: and J: under
`physical-2026-12-04-hiz-fixture-failed`.

A revised fixture uses a fresh post-copy GPU completion marker and retains
buffers until completion is proven. Its host tests cover the observed counter
pattern and rejection paths. Its WUHB
`6ae7553080741cb001469babd48103e5cf8a50359e20ecf6b9c47fc7706f8c14`
is separately staged for physical qualification; no result is assumed.
The revised fixture source and tests remain in the verified private artifact
`rc70-world-hiz-fence-20261204` pending physical qualification.


## Second physical fixture — HiZ unavailable

The revised WUHB `6ae7553080741cb001469babd48103e5cf8a50359e20ecf6b9c47fc7706f8c14`
passed the stock TV and GamePad readbacks and both deliberate equal-depth and
wrong-tail-depth controls. The first HiZ attempt reported `tv_bytes=0
drc_bytes=0`, with unchanged total allocation `11378688`; the fixture then
reported FAIL. Thus no HiZ pair was activated and this run cannot establish
HiZ correctness or performance. The captured serial log SHA-256 is
`59eaae12bd319979d209f4fb413f75b2326a780e7285ef299178b967b25ee586`,
mirrored and verified on C: and J: under
`physical-2026-12-04-hiz-fence-fixture`.

A third separately identified allocation-diagnostic fixture reports the
individual eligibility, size, budget, allocation and descriptor checks while
retaining paired rollback. Its WUHB is
`2c9f994af65b9e9d98c1a02e967a8a6c7ec56872b245fd0442f695eecda68a09`;
source, host-test results and artifacts are retained on C: and J: under
`rc70-world-hiz-allocation-20261204`.

The third physical run reached the first allocation: the queried TV and
GamePad sizes were 98,304 and 24,576 bytes, both aligned to 512 bytes, but
`MEMAllocFromExpHeapEx` returned null for the TV allocation. Both views kept
stock depth buffers; HiZ correctness and speed were not measured. The complete
serial capture SHA-256 is
`8d52b082661bd8ef42a4ce634b0ec3d9a2602c85809f5415345e7cd5531985fa`,
mirrored on C: and J: under `physical-2026-12-04-hiz-allocation-fixture`.

An earlier physical gameplay capture reported `default_heap=unverified`,
`probe_before=0`, `probe_during=0`, and `probe_same_heap=1` after a successful
default-allocator probe. The production memory initialization notes that the
containing MEM2 heap can report zero free bytes while a child serves default
allocations. The experiment's direct allocation from the containing heap may
therefore select an unusable allocator even when another heap has space. The
two observations do not prove the heaps in the separate runs are identical.
Any revision needs an explicitly owned, GPU-accessible allocation source with
bounded reserve and matching release, followed by fresh correctness checks.

`rc70-world-hiz-bulk.patch` is an unqualified follow-on to
`rc70-world-hiz.patch`: it uses the app-owned locked MEM2 bulk heap and
preserves a 48 MiB reserve, falling back if the heap or reserve is unavailable.
Host checks cover boundary admission, allocation failure, reserve loss after an
allocation, matching release and paired rollback. The affected PowerPC C
objects compile and link together. The gameplay candidate has not been
packaged, run in Cemu or exercised on hardware. No HiZ or frame-rate improvement
is claimed.

A standalone fixture using the revised allocator built as RPX SHA-256
`0329247c38be11d59785a0eaaa5326cc0eac5c2ac5c517cc8b22bc95f09ea716`.
In Cemu it initialized the bulk heap, then the stock readback rejected the
emulator's all-ones GPU-cycle sample and safely retained the resources. It
did not reach the HiZ arm, so this is not a HiZ correctness result. The RPX,
source archive and log are mirrored under `hiz-bulk-fixture-20261204`.

The full marker-selectable gameplay candidate subsequently built with the
separately identified Cafe 1.1.1 toolchain, and its RPX and WUHB hashes
passed the builder's output verification. The RPX is
`06489578f5b227c74b87594032f72ac60e15cc25573014dc6778bbbfd4ac6868`;
the WUHB is `bfec41773911057648a88fcd1f94756eaf5f85a29c552c700060dda12358f8cd`.
Matched-input Cemu saved-world lifecycles with the marker off and on both
reached terrain on both displays, moved, saved, exited and recovered the bulk
heap. The requested run reported zero HiZ bytes, so it exercised fallback and
does not validate hardware HiZ. Package and evidence are mirrored under
`rc70-hiz-bulk-candidate-20261204`. The distinct standalone fixture WUHB
`edae2bcd149dcce33a5a354804f55ea9e27050f6a43775ffa0646b7ae88a631f`
is staged for a physical allocation and pixel-parity check.

The physical bulk-heap fixture initialized its 224 MiB bulk heap and passed
the stock readbacks and deliberate depth controls, but again reported zero
HiZ bytes and failed before an enabled HiZ comparison. Its logging does not
identify which bulk admission or configuration branch returned zero. The user
observed the pattern change once, then return to its original colors, and did
not see the fixture exit; serial reports the fixture failure and application
exit. The capture SHA-256 is
`2a3fcc2281f1c5d5431aae22969e15c2825f2afbb935dc4bf7fc032e43324ad4`,
mirrored under `physical-2026-12-04-hiz-bulk-fixture`. The RC70 gameplay
package remained intact. This result establishes neither HiZ parity nor a
performance improvement; defer further console trials on this path until
independent evidence identifies a viable change.
