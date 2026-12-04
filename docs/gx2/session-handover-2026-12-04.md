# Wii U performance programme: session handover, 4 December 2026

## Mission and current state

The objective remains **unmet and active**: sustained physical native Wii U
single-player at 60 FPS or better, independently rendered TV and GamePad,
correct stock Full Performance graphics, gameplay, saves, streaming and memory.
See [active-goal.md](active-goal.md) and the original programme attachment.
Do not treat Cemu throughput, a test count, a package number or a synthetic
gain as completion. Preserve the security/authentication hold and defer
splitscreen-exclusive development. The latest priority is real frame-time
improvement, especially terrain, Re-Z, CPU/GPU overlap and streaming.
Acceptance also retains approximately 20 TPS, sub-60-second physical world
entry, Village and active-traversal workloads, stable memory and repeat
reopens, correct applicable passes, real automatic DRS qualification,
online-mode lifecycle and the previously established functional objectives.
The original programme has the complete acceptance gates; a shorter list in
this checkpoint does not replace them.

Canonical checkout: `C:\dev\personal\MCHorizonWiiU-canonical`, branch `main`,
remote `https://github.com/megabytesme/MCHorizonWiiU.git`. The fetched remote
was `aa18c639fd5bb00a099f550ae927765ca8858e50` at the checkpoint start.
The portable upstream recipe pins `0a875da91dbb0fdcb7ba8c42c11341aa229af51a`.
Use `git status -sb`, `git log origin/main..HEAD` and `git rev-parse HEAD`
for the authoritative final commit and push status; this document cannot
self-record its own commit hash. At checkpoint start, 64 commits were ahead;
the ordered-census commit was `0ada58c5588307ff9e00c27b3dd3cc63234b3857`.
The complete local commit list is available from Git, not a separate release.

Pre-existing working-tree changes to `tools/project_scratch.py` and
`wiiu/builder/test_project_scratch.py` show no substantive diff under
`git diff --ignore-space-at-eol`; preserve them. `.codex/config.toml` and
`.codex/agents/{engineer,evidence}.toml` are untracked local agent settings;
they are not a verified portable model-routing contract. Inspect before
changing or committing. Do not overwrite unrelated user work.

## Native toolchain and artifacts

The historical Cafe Toolchain **1.1.0** archive remains unavailable. The
separately identified reconstructed **1.1.1** toolchain builds native code;
it is not the historical compiler. Its candidate stage-one sysroot archive
SHA-256 is `2af85fed032aed2a2d4dc7f6b70a79363f1ef612ced9469c719e5de0af26c3a3`.
Native diagnostic, ABI, linker, package and Cemu lifecycle checks have passed
for the reconstruction, but independent-host reproduction and broad physical
qualification remain open. Exact inputs and limitations:
[recovery record](recovery-2026-12-03.md).

The previously successful supervised build, from WSL Ubuntu, uses the
host-specific recovered environment and 32 jobs. Use a **new output** or the
documented managed entry point rather than overwriting verified artifacts:

```sh
root=/var/tmp/mchorizon-rc70-toolchain-1.1.1
source "$root/environment.sh"
bash "$root/port-source/tools/build_cafe_game_isolated_candidate.sh" \
  --supervise --hosted-nightly "$root/output" \
  --source "$root/upstream" --inputs "$root/overlays"
```

The exact recorded output is `$root/output`; it is a historical reproduction
command, not permission to overwrite it. Source resources are private at
`$root/private-prepared-26.3` with `$root/private-prepared.inventory.json`;
never commit Mojang resources. The separate ordered-run candidate's full
build command and flags are in the system-temp `horizon-ordered-full-build.sh`
and its `ordered-opaque-candidate-20261204/build-record.json`. The WSL VHD
capacity limit remains unchanged; at this checkpoint `/var/tmp` reported
246 GiB total, approximately 66 GiB used. Do not infer that a workspace is
disposable solely from its name.

Evidence and packages are mirrored under
`C:\dev\personal\MCHorizonWiiU-artifacts` and
`J:\dev\personal\MCHorizonWiiU-artifacts`. Verify hashes before use. Important
package identities (SHA-256):

| Package | WUHB | Evidence and qualification |
| --- | --- | --- |
| Historical RC70 rollback | `b97e7de16f8c4888927e8a8f9f3abeb8e3bf578179f727294acf47bb6f472d29` | [RC70](rc70-qualification.md); exact SD copy and backup verified at checkpoint |
| Corrected Re-Z fixture | `52efdf7eb2eba85c07475ed207c0e769f8b062e212120b33ade8e6f14a3f46bf` | `gx2-rez-pair-fence-20261204`; host and Cemu parity, physical timing pending |
| Opaque draw-receipt candidate | `f93b3f593eab43d23341ca9f9e4ef5123f13e00813ec99ce577cd8cb45661ede` | `opaque-draw-receipt-candidate-20261204`; Cemu activation only |
| Ordered mixed-run candidate | `86d8b0e80303c8faf8226c4fd467da930a58006407c94ed071e915b5ed059e4b` | `ordered-opaque-candidate-20261204`; Cemu lifecycle and synthetic parity, physical speed unknown |
| Ordered coverage census | `84b663029e1e44398d528e0cf53b7c9c0b006c00d16361ecbad6a379833117a1` | `ordered-opaque-census-20261204`; instrumented diagnostic only, not a benchmark package |
| Instrumented pass profiler | `fb27ba2ab6744bece2874ee090eedd7dc7cee38465509cd3d9974104a684ee94` | `rc70-gpu-pass-package`; diagnostic, not RC70 replacement |

## SD and supervised work

At checkpoint the SD was mounted as `G:`. Active
`G:\wiiu\apps\HorizonWiiU\HorizonWiiU.wuhb` and
`HorizonWiiU.wuhb.rc70-pre-quad-20261204` both hashed to the RC70 value above.
Only `gx2-profile.enable` was present among `gx2-*.enable` files, containing
plain `4`. The instance `RC29-Qualification` had `inactivityFpsLimit:"minimized"`,
render distance 6, simulation distance 5; its graphics file had
`full_performance`, resolution 75 and dynamic resolution disabled. Recheck
before a test. Plain `4` alone is not proof of complete applicable passes:
earlier runs logged `0x200` for omitted screen effects, and the separate
screen-effects marker was not present at checkpoint.
`G:\wiiu\apps\HorizonReZ\HorizonReZ.wuhb` matched the
corrected Re-Z hash; the earlier `.first-fixture` and `.readback-fence`
packages remain alongside it. Launcher's visible title is **GX2 Re-Z
Diagnostic**. No SD contents were changed for this checkpoint.

The next useful supervised test is the corrected standalone Re-Z fixture,
with a fresh serial recording. It opens no world and requires the parity
result, final result, and 48 positive per-output paired GPU samples; missing
GPU clocks do not establish timing. Read its
[protocol](../../wiiu/diagnostics/gx2-rez/README.md), preserve the serial
capture and require normal shutdown. First resolve or explicitly bound the
other affected diagnostic checks listed below. The user has requested that previous
shared synchronization failures be corrected across affected fixtures before
new physical tests. The shared readback helper now routes through Re-Z's
completion marker and guarded retirement; see diagnostic pitfalls below.
No further HiZ or automatic-quad physical runs without new evidence.

Use the same saved world and settings, Minimized-only inactivity limit, a
fresh serial log, pass activation receipts and enough but not excessive dwell
for later gameplay A/Bs. Prevent profile ring rollover; preserve captures
before changing markers. A frame submission is not necessarily a unique flip.

## Measurements and experiment decisions

**Physical, not acceptance:** same RC70 package at fixed 75%, 205 sections per
display: stock 17.782, 24-byte 17.623 and 20-byte 17.905 paired submissions/s.
The arms differ in partial-pass records and indices; they do not establish a
compact-format speedup. [Physical evidence](physical-2026-12-03-compact.md).
Compact formats may still save memory. The recorded solid replay arm had no
admission/retirement receipt and proves no replay activation. The screen-effects
arm submitted the missing pass, but is not a matched speed comparison.
HUD lanes had steady-state activation but no complete-pass matched speedup.
Grouped presentation and GamePad overlap both looked correct on a direct TV;
the earlier Blackmagic/OBS black HDMI and audio loss is most likely a capture
chain or receiver interaction, not an established console defect. Sustained
matched throughput for those modes remains open.

**Physical automatic quads:** matched 215-section cohorts measured 18.844
control versus 15.900 trial pairs/s, with limitations described in
`wiiu/diagnostics/gx2-auto-quads/README.md`. Deprioritise. AFK pacing and
profile ring rollover affected an earlier capture; do not reuse those
intervals as a direct benchmark.

**Physical packed atlas:** exploratory marker-off/on measured 16.489/17.162
pairs/s in incomplete-pass windows with differing uploads. Both looked
correct to the user; neither a convincing speedup nor stock parity is proved.
Cemu live-world comparison showed six differing TV pixels in a distant 3×2
region; synthetic perspective tests passed. The discrepancy remains open.

**Physical GPU pass diagnostic:** at 209 sections per output, median/p95
world-setup intervals were TV 6.598/7.234 ms and GamePad 4.098/4.600 ms;
solid terrain was TV 19.384/19.774 ms and GamePad 8.207/8.377 ms. These are
GPU command-stream intervals, not pure execution: starvation, CPU submission,
synchronization and scheduling can contribute. See the full eight-pass table
and trace limitations in [physical evidence](physical-2026-12-03-compact.md).
Physical CPU samples showed world update 0.184/0.664 ms median/p95, including
streaming; no worker CPU-time or full core-residency proof exists.

**Cemu/host shader evidence:** opaque-only shader activation was independently
reported on both outputs with screen effects, but live images differ between
unfrozen sessions; fixed-scene tests pass and live parity remains open. Ordered
mixed-section runs preserve quad order and use the opaque shader only when all
four vertex flags allow it. Synthetic mixed/cutout/order negative controls
passed on Vulkan and OpenGL. Instrumented Cemu stationary intervals showed
25.93% versus 88.03% opaque quads, but roughly 3.8 times as many indexed
packets per quad. These were not identical live scenes or hardware timings;
do not promote the path on coverage alone.

The bounded longest-opaque-span planner is a separate experiment, not a
qualified improvement. Its host test exhaustively checks 65,536 vertex-flag
patterns, invalid input and fragmented sections; at most three ordered runs
are emitted and any unselected opaque quads use the ordinary shader.
See `wiiu/diagnostics/gx2-opaque-terrain/largest_opaque_run.rs` and
`rc70-largest-opaque-run.patch`. It requires `gx2-opaque-terrain.enable`,
`gx2-opaque-runs.enable`, and `gx2-opaque-largest.enable` on its own candidate;
the census adds `gx2-opaque-run-census.enable`. The separately staged screen
effects marker is `gx2-screen-overlays.enable`. These markers are absent from
the current RC70 SD setup. A native build and actual coverage comparison must
be checked in the checkpoint addendum before further use.

**Checkpoint build state:** the bounded candidate was already running in WSL
when the handover was requested. Its source and output are in
`/var/tmp/horizon-bounded-runs-20261204`, with `build.log` and the preserved
invocation under `bounded-opaque-span-20261204` on C: and J:. At 19:49 UTC,
Cargo PID 774 and the native `horizon_wiiu_loading_app` Rust compiler PID 4157
were live, with the latter using a CPU core. This is not a completed build or
an artifact qualification. On resumption inspect those processes and the log
before starting anything: `ps -p 774,4157 -o pid,etime,stat,args` and
`tail -40 /var/tmp/horizon-bounded-runs-20261204/build.log`. If completed,
verify the exit/result, code heap, WUHB and embedded RPX, preserve the build
receipt and hashes on C: and J:, then use the same binary for marker-off/on
Cemu coverage and parity checks. If failed, preserve the log. Do not launch a
second build just because a tool observation timed out.

**Rejected/held approaches:** hardware auto-quads above; compact formats as a
speed intervention; replay without proof of activation; old axis/backface
culling changed visible terrain despite ~41% fewer indices; greedy merging
changes stock fog interpolation and packed UV semantics; and prepared frustum
optimization passed 230,000 host cases but worsened matched Cemu solid stages
(TV 2.429 to 3.324 ms, GamePad 2.432 to 3.104 ms). HiZ standalone allocation
never established enabled-path comparison and its color patterns were not a
gameplay defect; defer until independent allocation and correctness evidence.
Re-Z's first physical fixture failed readback before the comparison, so it
provides no depth-scheduling result.

## Diagnostic pitfalls

The earlier shared fence incorrectly expected the **pre-wait submitted**
timestamp to advance. Real hardware showed `before=4 submitted=4 retired=5`
after completion. The corrected Re-Z helper queues a fresh bottom-cycle
marker, verifies completion and post-wait retirement, and retains resources
on unproved completion. The common explicit-readback stage/teardown now uses
that same implementation, affecting opaque and HiZ fixtures as well as its
own standalone fixture. The shared and Re-Z host fault tests passed; the
rebuilt ordered opaque RPX
`49875f6282ccd4e5d43e02734f1b050e64bcbc42b53a2cfab68e6e648edc96c3`
passed 20 Cemu Vulkan records. The HiZ build against the ordered source failed
linking its unrelated `horizon_wiiu_hiz_*` symbols; compile alone is not a
qualified HiZ fixture. No hardware result for the shared fix exists yet.
Cemu can lack GPU cycle values; an emulator pass is not a Wii U timing result.
Preserve the old failure logs and corrected fixture logs.

The shared readback fix does **not** finish the broader timestamp audit.
`gx2-drs60/drs_probe.c`, `gx2-light-packing/main.c`,
`gx2-half20-light/main.c`, `gx2-solid-display-list/main.c` and the separate
pair-retirement path in `gx2-world-hiz/main.c` still compare a submission
counter with a pre-finish value. Some checks may intentionally require a new
submission, but they must be reviewed against the actual queue semantics and
fixed or proven safe with host negative controls and relevant Cemu/native
qualification. Do not request further physical console testing while this
user-requested audit remains unresolved. The HiZ stage-helper fix alone does
not fix its separate pair-retirement condition.

## Ten prioritised opportunities

These are hypotheses or existing opt-in candidates, ordered by expected impact
and evidence, not promised speedups. Every path needs independent output,
world integrity, load/save, memory and full-pass checks.

| Priority | Opportunity and mechanism | Evidence | Complexity | Required next tests |
| --- | --- | --- | --- | --- |
| 1 | Re-Z: reduce overdraw/shader work using correct depth scheduling | Large solid command interval; fixture corrected, hardware result absent | Medium–high | One standalone physical parity and 48-pair timing run; only then guarded gameplay A/B |
| 2 | Opaque-only native shader: avoid discard where material guarantees opacity | Both-output Cemu draw receipt; fixed-scene parity; live parity unresolved | Medium | Same-state pixel parity, full-pass physical matched A/B with activation receipts |
| 3 | Bounded opaque span: increase cheap-shader coverage with at most three runs | Full splitting 26%→88% coverage but ~3.8× packets/quad in Cemu | Medium | Native/Cemu compile, compare coverage and packets same binary, fixed-scene parity, then hardware if worthwhile |
| 4 | Conservative prefix/suffix frustum trim of contiguous solid quad blocks | Existing range draw can preserve order without extra draw calls; old axis method was wrong | High | Independent AABB oracle incl. boundary/animated cases, exact full-output parity and CPU cost, matched physical runs |
| 5 | Terrain texture addressing/instruction reduction | Packed atlas reduces shader dependencies; six live TV pixels differ | High | Freeze scene, explain/fix discrepancy, negative controls and complete-pass hardware timing |
| 6 | CPU/GPU overlap and resource retirement | Long command intervals may include starvation; overlap visually correct direct TV | High | Matched sustained complete-pass grouped/overlap arms, queue/retirement traces and flip evidence |
| 7 | Render setup/state simplification only with proven ownership | World setup is several ms; context restores and RC28 bind reductions already have correctness reasons | High | Instrument state transitions, prove redundant operations and negative controls before same-scene hardware A/B |
| 8 | Mesh/geometry reduction respecting UV and per-vertex fog | Terrain cost substantial; naive greedy/axis versions violate parity | Very high | Prove texture repetition, interpolated fog, lighting and transparency equivalence; full-scene differential and physical timing |
| 9 | Streaming/worker contention | Shared process-wide worker pool; world-update timer small but does not prove no contention | Medium | Existing scheduler observer and matched worker-count trials, plus CPU/core-residency evidence; preserve save and traversal |
| 10 | Loading and memory/bandwidth: reuse, bounded residency and safe placement | Cold loading and memory limits remain acceptance gaps; compact formats save bytes | High | Paired cold/warm and traversal tests, high-water/fragmentation/retirement checks, verify MEM1 placement before/after |

## Models, storage and remaining requirements

This session actually dispatched `gpt-6.2-sol` for geometry and
`gpt-6.1-sol` for visibility/world setup and streaming at the user's explicit
request. They reported read-only findings; no source changes or SD access.
The tool advertises other Sol/Astra/Luna variants, but availability and
effective assignments can change. The existing local `.codex` files name
older defaults; do not assume they were effective. This session's goal tool
reported approximately 11.2 million consumed tokens and no token budget;
per-model cost or remaining provider allowance is not exposed by that tool.
Use economical routing, reserve higher capability for bounded hard work, and
avoid wait polling without an active receiver.

Storage preflight, owned scratch and bounded retention implementations are
present, but managed native build qualification/deployment and measurement
remain open. Existing scratch is report-only unless explicitly owned; retain
Cargo caches, pinned sources/toolchains, verified packages and evidence. Use
only supported space-reclamation mechanisms, preserve the VHD capacity and
avoid new general-purpose cleanup infrastructure. See
[storage design](storage-maintenance-design.md). The security hold remains.

## Resume

1. Read this handover, the [graphics architect briefing](graphics-architect-briefing-2026-12-04.md),
   current Git status and the [machine ledger](active-goal.json). Verify the
   final checkpoint addendum and actual build/process state before retrying.
2. Finish or bound the outstanding diagnostic timestamp audit above. Then
   verify the SD package, markers, settings and Re-Z fixture hash before a
   single supervised corrected Re-Z run; preserve and reduce serial evidence.
3. Continue opaque shader and bounded-span qualification only if measured
   savings justify submissions; develop independent geometry/visibility and
   CPU/GPU work in parallel. Never claim 60 FPS or promote an unqualified path.

Do not repeat a physical test simply because a previous session ended. The
user handles power, SD swaps and Wii U system menus. Serial COM Monitor was
used on COM6 at 57600 baud; start a fresh capture, stop it after shutdown,
copy and hash the serial and profile evidence, and restore the known-good
package/markers. For opaque-only and any eventual combined candidate, verify
the build-time features, profile byte, marker receipt, screen-effects pass,
GPU retirement and saved-view equivalence before requesting the console.
