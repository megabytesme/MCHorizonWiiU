# Wii U active engineering goal

> **7 December 2026 overnight checkpoint (Functional integration -> `main`, Phase 4 experimental, 5P multiplayer branch):**
> - **`main` consolidated (`ad25a0041`)**: Integrated Phase 1, Phase 2, Phase 3 (`P3-T8` screen-effects-compatible frame overlap + Re-Z + MEM1 + grouped solid cache, enabled by default without manual `.enable` marker files), and all overnight functional fixes (Nintendo `swkbd` + GPU overlap drain, repaired native OSK, `TextKeyboard::System` setting, `VPAD`/`KPAD` controller naming & bounded rumble, `AX` loading-music stop & mixer pacing, `Horizon Official` default server migration, controller F3 radial toggle & desktop/Wii U telemetry parity, `argv[0]` `<app_root>` isolation). Verified by `verifier-func` (Claude Sonnet 5.5 High) PASS, `phase2_code_heap_audit.py` (`+280.94 KiB`), and Cemu `fv4` (`rc=0`, `omitted_passes=0x0`, `bulk_free=234880920`). Deployed as **Horizon Wii U** (`4a755032...`) on `G:\wiiu\apps\HorizonWiiU\`.
> - **Phase 4 (`antigravity/performance-phase4`, `bd34008b...`)**: Implemented readiness-aware adaptive `worker-nice` (resolving Cemu's 650 s cold-spawn timeout in `p4v1`) and Phase 1 CPU overlap prep + `GroupedSolidCache` capacity reuse (`+281.62 KiB` code-heap headroom). Deployed as **Horizon Wii U Experimental** on `G:\wiiu\apps\HorizonWiiUExperimental\` with isolated writable root and physical ablation switches (`gx2-worker-nice.enable`, `gx2-mem1-all-cbdb.enable`, `gx2-overlap-defer-flip.enable`). Physical 60 FPS hardware verification remains pending user return.
> - **Local Multiplayer (`antigravity/local-multiplayer`, `a349b5847`)**: Designed and implemented default-off 1–5 player Wii U local multiplayer (`KPAD` 4-channel input/rumble, `SeatManager` + 1–5 TV/DRC layouts, global `SwkbdCoordinator`, GX2 multi-view renderer, `CafeMultiplayerSession`), verified with host tests and `powerpc-nintendo-cafe` check; Cemu 5-controller runtime qualification queued next.
> - **References:** [Functional registry](functional-qualification-registry.md) · [Phase 4 registry](phase4-experimental-registry.md) · [Multiplayer registry](multiplayer-qualification-registry.md) · [Physical performance history](physical-performance-history.md)

> **7 December 2026 checkpoint (`P3-T8` screen-effects frame-overlap fix verified):** `antigravity/native-performance-phase3` resolved `overlap_blocked_by_screen` via `06-overlap-screen-effects.patch` (`gx2-overlap-screen-effects.enable`, `phase3-opt2-ose` `2d24f566...`, `5/5` Rust unit tests, Cemu Village FULL PASS). Physically achieved **`52.645` paired/s** across full gameplay (`130.383 s`, `6,864` pairs) and **`52.820` paired/s** settled (`90.289 s`, `4,769` pairs, **`P50 = 16.74 ms`**, `P95 = 25.57 ms`, `P99 = 29.36 ms`, **`20.003 TPS`**, **`submit = 1.552 ms`**, `redraw = 11.989 ms`, `gx2_wait = 7.668 ms`, GPU `13.977 ms`, **`0x0` omitted passes across all `65` windows**, `6,720` overlapped frames, `0` fallback/forced drains, `save_barrier_ok`, `bulk_free=234880920`). Sustained **60 FPS** remains **unmet** (`~2.1 ms` avg remaining; next: `worker-nice` traversal/loading check, `all_cbdb`/`defer_flip` ablation on `P3-T8`, remaining `redraw` + `gx2_wait` costs).
> - **References:** [Physical performance history](physical-performance-history.md) · [Phase 3 registry](antigravity-phase3-registry.md) · [Upstream maintenance](upstream-maintenance.md) · [Machine-readable status](active-goal.json)

> **6 December 2026 checkpoint (Phase 3 offline implementation & Cemu qualification complete):** `antigravity/native-performance-phase3` adds fixed `worker-nice` (`INTEGRATED_TICK` & `REGION_WRITE` protected), `phase3-opt2` (`-220,544 B` loader footprint below `phase2-oz` via Cafe dedicated-server DCE), guarded both-output MEM1 (`gx2-mem1-all-cbdb.enable`), overlap `defer_flip` (`gx2-overlap-defer-flip.enable`), grouped solid draw cache (`gx2-grouped-solid-cache.enable`), `29/29` conservative VisGraph fixtures, and `P2-T7` spike attribution. Supervised physical Wii U qualification (`P3-T1`–`P3-T7`) is queued next; sustained physical **60 FPS** remains **unmet** until verified on hardware.
> - **References:** [Phase 3 checkpoint handover](session-handover-2026-12-06-phase3-checkpoint.md) · [Phase 3 registry](antigravity-phase3-registry.md)

> **6 December 2026 checkpoint (Phase 2 complete):** The programme remains **active** and the sustained physical **60 FPS** objective remains **unmet**.
> - **Demonstrated in tested scene (`146`-section settled Village, fixed 75%, RD 6, SD 5, DRS off, `0x0` omitted passes, independent TV + GamePad):** Phase 2 combined candidate **`P2-T7`** (`phase2-oz` + `BASE + gx2-rez-terrain.enable + gx2-frame-overlap.enable + gx2-mem1-tv-cbdb.enable`) achieved **48.188 paired submissions/s** over `72.321 s` (`3,485` pairs, `20.752 ms` avg, `16.89 ms` median, `34.18 ms` P95, `39.03 ms` P99, `11.997 ms` GX2 27 MHz GPU interval, `5.432 ms` explicit GX2 wait, **`19.994 TPS`**, `bulk_free=234880920`, `save_barrier_ok=true`, `0` playing rollover). **30 FPS and 40 FPS paired-throughput milestones are demonstrated in this tested scene.**
> - **Still outstanding:** Sustained physical **60 FPS** (`<= 16.67 ms` avg & tight tails), independent **unique physical scanout** verification, **heavier-scene & active traversal/Village** qualification, broader **conservative visibility (`visgraph_cull`)** correctness validation, resolving the **`160-2200` `opt-level=2` code-heap overflow**, fixing **`worker-nice` TPS starvation (`INTEGRATED_TICK`)**, and remaining functional gates (sub-60 s loading, automatic DRS, online mode).
> - **Provisional baseline:** `P2-T7` on `antigravity/native-performance-phase2` (`83fe6d9a1` + handover docs). Preserve `RC 70` (`b97e7de1...`) rollback, the security/authentication hold, independent outputs, and world integrity; keep splitscreen-exclusive work deferred until ordinary single-player gameplay is thoroughly optimised.
> - **References:** [Physical performance history](physical-performance-history.md) · [Performance roadmap](performance-roadmap.md) · [Phase 2 registry](antigravity-phase2-registry.md) · [Session handover (2026-12-06)](session-handover-2026-12-06.md) · [Machine-readable status](active-goal.json)

> **4 December checkpoint (historical):** The programme is active and the 60 FPS objective
> remains unmet. The current verified SD rollback is RC70; the physical
> 205-section stock/24-byte/20-byte results were 17.782/17.623/17.905 paired
> submissions per second, with incomplete-pass limitations. Native Cafe 1.1.1
> reconstruction works as a separately identified candidate; it is not the
> missing historical 1.1.0 compiler. Prioritise corrected Re-Z qualification,
> opaque terrain correctness and meaningful frame-time reductions. The
> historical status, queues and pending labels below describe earlier dates;
> use the [session handover](session-handover-2026-12-04.md),
> [architect briefing](graphics-architect-briefing-2026-12-04.md) and
> machine-readable checkpoint for the current state. Maintain the security
> hold, independent outputs and world integrity; defer splitscreen work.

Status active. Baseline verified on 26 November 2026. Canonical development is on
`megabytesme/MCHorizonWiiU:main`; the programme started at
`deb2e4dcb73976abcc432ab6986ebceb647c2619`. The measured candidate remains
RC 38, assembled tree `8ecf49ba0a2c12da512ccc803730d79ece8aeb61`, Horizon
`0a875da91dbb0fdcb7ba8c42c11341aa229af51a`, Cafe Toolchain 1.1.0.
Both local package hashes match the build receipt. RC 35 is the physical
fallback. [Machine-readable status](active-goal.json) Â· [RC 38 evidence](rc38-validation.md)

## Single-player qualification comes first

Prioritise ordinary single-player gameplay with stock Full Performance,
fixed 75%, separately rendered TV and GamePad views, and the original
settled saved-camera workload. Qualification requires repeated
physical 60 FPS-equivalent windows, correct native shaders and applicable
stock passes, meaningful terrain coverage and stable memory. Keep
optimising when throughput exceeds 60.

Consolidate the major experiments into a small stock and trial package
set. Compare HUD storage, grouped presentation, verified retirement and
terrain bandwidth at matched settings before changing defaults. Measure
loading, traversal and automatic resolution separately. Physical
qualification remains supervised while host, Cemu and source work
continues. [Physical A/B queue](post-rc35-queue.md)

## Independent views and local players

The primary 60 FPS workload requires separately rendered world views on
TV and GamePad. Each output submits its own world geometry, projection and
depth work. Both can reuse immutable terrain, model and texture resources.
Resampling one finished world image across the displays is optional for
compatible single-player views. That mode has its own results and is
excluded from primary acceptance.

The local multiplayer architecture targets four TV seats and one GamePad
seat in a shared world, each with its own camera, controls, player state,
inventory and HUD. Establish independent dual-output performance first,
then qualify two independent local views, two TV seats, four TV seats,
and the fifth GamePad seat. Retain the existing native viewport and
separate sort-order fixtures. After physical single-player qualification,
adapt the smallest practical two-player path from upstream Horizon's
player clients, controller routing and integrated-server connections.
Measure the incremental CPU, GPU, memory, streaming and simulation costs
before expanding that architecture.
[Independent rendering and splitscreen roadmap](independent-views.md)

## Acceptance and current evidence

| Outcome | Completion evidence | Latest verified evidence |
| --- | --- | --- |
| Sustained native gameplay | Repeated settled physical windows of at least 60 seconds on stock Full Performance, fixed 75%, DRS off, render 6 and simulation 5, with the saved 174-section view independently rendered on both outputs. Record paired cadence, unique flip evidence where available, frame-time tails, terrain, TPS, visuals and memory. Keep separate heavy and traversal results. | RC 38 delivered 19.971 paired submissions/s over 98.593 seconds at fixed 75%, with a 54.391 ms p99 interval. Two shorter windows delivered 20.011 and 20.001 pairs/s. The matched fixed 50% sweep reached about 29.92 pairs/s. |
| Persistent authenticated MCP | One owner-approved full-scope grant across Night, games, process and console restarts and compatible updates. Exercise the complete launch, capture, settings, save/reopen, benchmark and multiplayer sequence, plus revocation and rejection of unknown clients. | RC 42 reused the RC 26 disposable grant in Cemu and exercised Night, launch, live graphics, save and return, and benchmark status and report reads. Physical restart and the remaining tool flow are still pending. |
| Usable loading | Below 60 s on physical Wii U. Measure first responsive gameplay, first paired terrain and settled terrain at comparable cache states. Target substantially faster reopening with a 30 s stretch goal. | RC 38 first returned game frame 116.798 s after upgrade and 106.918 s on warm reopen. First paired terrain 124.937 s and 114.999 s. The warm run restored both preparation snapshots. |
| Online mode | Physical account-backed join, terrain, movement, clean disconnect and rejoin. Qualify profile certificates, SRV and bounded, cancellable requests. | RC 43 reused the approved grant and account in Cemu, joined and rejoined a secure online-mode server and moved 28.49 blocks. Physical qualification is pending. |
| Automatic DRS | Qualified physical timing and upward/downward transitions at 30 and 60 targets, stable surface allocation and native HUD on both outputs. | Physical upward transitions at 30 FPS. The corrected 60 FPS probe boots in Cemu and reports unavailable GPU endpoints there. |
| Village streaming | At least 95% eligible terrain time on the original route and rules. | RC 33 measured 62.34%. Separate RC 33 stationary control was 99.64% eligible at fixed 100% and 562 sections per output. |
| Rendering and splitscreen | Improve the 32-pass matrix with dual-output checks. Qualify the five-seat architecture incrementally with independent camera, HUD, controller, world and resource ownership. Test nearby and distant seats and distinguish renderer fixtures from full local gameplay. | Separate TV and GamePad projections are active for one player. The native viewport fixture passed 12 nearby and distant layout cases in Cemu, with five independent cameras at its largest layout. Physical timing and local player integration remain open. [Native fixture](../../wiiu/diagnostics/gx2-independent-views/README.md) |
| World and lifecycle integrity | Save/reopen, foreground and clean exit loops with readable saves, stable memory and no increasing retained allocations. | RC 38 restored the saved pose on reopen and returned the GX2 bulk heap to 234,880,920 free bytes after the first save and exit to Night. |

## Current work

- Keep tonight's changes in independent rendering, resource retirement,
  terrain, loading, DRS and Cemu correctness. Authentication, permissions
  and security controls are on hold for separate review.
- RC 70 built with the recovered pinned Cafe toolchain and verified Cargo
  cache. Its native RPX and WUHB passed verification and its reconstructed
  source recipe is on canonical main. The supervised queue keeps RC 61
  first and groups the later independent switches into one follow-up
  deployment. [RC 70 qualification](rc70-qualification.md)
- RC 69 passed four offline Cemu saved-world runs with stock terrain,
  24-byte vertices, 20-byte vertices and recorded solid draws. Each run
  reached 100 sections per display before a 60-second dwell and completed
  movement, save, audio, heap recovery and normal exit. Each
  stationary display capture matched its stock counterpart byte for byte.
  The compact layouts each held 318,508 eligible vertices in the matched
  651-section resident set. The 20-byte layout saved 1,274,032 payload
  bytes relative to the 24-byte layout. A separate instrumented Cemu
  replay verified actual stride and shader use on each output. The
  same-run solid replay reducer
  joined 1,680 paired frames, including 1,545 with warm lists on both
  displays. The exact RC 69 recipe includes all five verified source
  deltas. Physical throughput is still pending.
  [RC 69 qualification](rc69-qualification.md)
- The Windows CafeGLSL compiler reproduced RC 69's exact stock terrain
  GFD. The gutter trial cut dependent issue groups before the texture
  sample from eight to five and matched both first saved-view captures
  in Cemu. The new standalone paired atlas fixture passed all 40
  cutout, translucent and control records on both Cemu backends. The
  retained comparison still exposes two TV RGB differences with the
  gutter shader. The compact atlas float address calculation failed
  both outputs in a separate controlled probe. Physical and gameplay
  qualification remains open. [Terrain shader trials](terrain-format-trials.md#stock-point-atlas-addressing)
- The matched RC 68 warm HUD test reduced the first ready Game frame
  from 55.825 s to 50.990 s on reopen in Cemu. Both arms retained the
  starting player pose and terrain slots and recovered the full bulk
  heap after each save. [Matched warm reopen](warm-hud-replay.md#matched-rc-68-comparison)
- The scaled RC 69 vignette trial cleared the early screen-effect
  omission on both outputs. From 3 to 12 seconds after the first paired
  frame, the stock run was partial on 209 of 209 terrain frames. The
  overlay trial was complete on all 160 frames, and all 191 frames in
  the control with vignette disabled were complete. The trial had one
  opening retirement frame with no terrain, followed by a complete
  pair. The scaled route awaits physical qualification.
- The RC 69 back-face and axis-range arms saved and exited cleanly in
  Cemu. They both removed visible terrain on TV and GamePad. The axis
  variant submitted 41% fewer indices in the matched 124-section cohort
  and raised host solid submission time. Both arms are held from physical
  timing while the geometry is corrected. [Physical queue](post-rc35-queue.md#physical-qualification-order)
- The RC 69 opaque no-kill trial retained byte-identical stationary
  captures on both displays. A fresh Cemu draw probe verified the exact
  no-kill shader on both displays with culling disabled. Physical cost
  remains pending. [Paired draw coverage](terrain-format-trials.md#rc-69-gameplay-draw-coverage)
- Automatic-index quads matched warm stock indexed triangles in all 22
  standalone output checks on Cemu Vulkan and OpenGL. The tested native
  package is queued for supervised primitive parity. GPU bandwidth and
  frame-time gains are unmeasured.
  [Automatic-quad fixture](../../wiiu/diagnostics/gx2-auto-quads/README.md)
- Three original RC 69 Village flights reached both stock readiness gates
  and completed in offline Cemu. Two automated runs completed report
  capture, save, heap recovery and title exit without manual input.
  Terrain coverage ranged from 36.69% to 62.86%. At each first loss
  only one of four forward sample points had a ready region and stable
  lighting, with no ready or active mesh work at those points. All 1,095
  sampled upload attempts across the three flights published or returned
  empty. The next streaming measurement covers server generation, dispatch
  and client arrival. The physical Village baseline remains RC 33.
  [Village trace](host-stage-profile.md#rc-69-stock-village-replay)
- RC 49 halves the native index payload for eligible sorted sections and
  reuses the decoded block entity model document. Exact native packaging
  and host checks passed. [RC 49 qualification](rc49-qualification.md)
- Offline analysis of the settled physical RC 38 capture measured 29.965 ms
  per loop in the two HUD callbacks, including synchronization. RC 33 Village
  continued uploading meshes during the terrain dropout. The capture leaves
  the cause of the dropout unresolved. [Host stage timings](host-stage-profile.md)
- RC 50 frees mesh admission slots held by unstarted work beyond the visible
  area. In the host traversal fixture, one chunk of camera motion admitted
  20 newly visible sections from a full queue. The exact native build passed.
  Village coverage still needs measurement. [RC 50 qualification](rc50-qualification.md)
- The grouped HUD trial reached a verified retired pair in offline Cemu.
  The corrected harness captured TV and GamePad independently before and
  after the dwell, then verified movement, save and GX2 bulk heap recovery.
  The three matched physical arms are staged. [Grouped HUD trial](grouped-hud-trial.md)
- RC 51 consolidates the opt-in renderer arms, memory inventory and GPU/CPU
  profiling into one native package for matched comparison. Its native
  package and combined host checks passed. [RC 51 qualification](rc51-qualification.md)
- RC 52 reduces prepared resource work, retries transient DRS allocation,
  and packages exact compact terrain formats for physical A/B. Cemu's
  multicore recompiler reached gameplay, rendered both displays and saved
  the moved player. [RC 52 qualification](rc52-qualification.md)
- RC 53 packages the forward upload fix and verified warm reopening.
  The bounded host fixture admitted 28 forward sections from a full
  queue and rearmed each parked request. [RC 53 qualification](rc53-qualification.md)
- RC 54 packages guarded scaled screen effects, a clear-fog opaque shader,
  and frame-stage timing. A matched interpreter replay drew the live
  underwater overlay on both displays and saved the same camera in both
  runs. The one-section fixture isolates overlay parity. The clear-fog
  recompiler replay stopped at the existing farmland startup fault before
  reaching a draw. [RC 54 qualification](rc54-qualification.md)
- RC 55 adds physical worker and GX2 queue observations and optional warm
  mob data reuse. Exact Cemu cold and warm launches saved the same pose
  and recovered the bulk heap. The warm round adopted the mob base, with
  the preparation span falling from 12.603 to 7.235 seconds.
  [RC 55 qualification](rc55-qualification.md)
- RC 56 adds a passive cave graph, earlier cancellation of mob preparation,
  and Cemu farmland key checkpoints. The native build passed. The exact
  cave heuristic can hide a visible corridor. A connectivity-only host
  variant kept the corridor and reduced projected proxy candidates.
  Active culling awaits proof of native depth coverage. [RC 56 qualification](rc56-qualification.md)
- RC 57 cuts intermediate block-grid traffic and trials earlier GX2
  submission while the previous flip is pending. The host grid fixture
  matched all 4,056 sections and cut its measured grid-fill span by
  13.5%. Both grouped Cemu arms kept the saved movement and stopped at
  HUD lane teardown. The stock direct run drew up to 147 sections per
  display and passed save and heap checks. The staged grouped physical
  arms await resolution.
  [RC 57 qualification](rc57-qualification.md)
- RC 59 isolates passive terrain-tile sampling and adds classified HUD
  retirement receipts. The clear shader fixture passed both outputs.
  Stock Overworld fog excludes the clear shortcut from the performance
  workload. A corrected standalone HUD reducer passed both recompilers
  after the old wrapper failed at arena teardown. The corrected full
  game build is in progress. [RC 59 qualification](rc59-qualification.md) ·
  [HUD reducer](hud-retirement-reducer.md)
- RC 60 fixes the grouped HUD wrapper and adds a bounded TV depth
  MEM1 trial. The grouped control, early-requested and MEM1 arms passed
  independent output, save, audio, heap and exit checks in Cemu.
  The physical comparisons are staged. The positive early submission
  event remains unobserved. [RC 60 receipt](rc60-qualification.md)
- Guarded stock-fog terrain passed 12 dual-output RGBA fixture cases.
  The two recompiler modes passed the corrected PowerPC condition-register
  probe, and the unchanged RC 59 grouped game completed on the patched
  emulator. [Stock fog fixture](../../wiiu/diagnostics/gx2-near-fog/README.md) ·
  [Cemu recompiler evidence](../../wiiu/cemu/RECOMPILER.md#condition-register-liveness)
- RC 61 exercised the GamePad entry-drain skip in ordinary grouped
  Cemu play and reached clean saves with both outputs. Its near-fog
  branch submitted a small share of the settled workload. The package
  also removes repeated generator-settings reads. Five same-process
  Cemu entries completed with the same full GX2 bulk recovery at every
  save. Warm entries reached Game in 54.0–55.0 seconds. Physical
  loading and native heap measurements remain open. [RC 61 evidence](rc61-qualification.md)
- The solid display-list fixture matched both outputs with 174 draws
  and 32,736 bytes per view. Its ordinary presentation finish retired
  both lists before readback at native size and with separate stock 75%
  targets. RC 62's passive Cemu census found 1,206 hypothetical hits in
  1,320 eligible pairs per view across qualifying windows. The physical
  census and signed-atlas comparison are staged. A bounded gameplay
  cache still needs lifecycle and timing evidence. [RC 62 evidence](rc62-qualification.md)
  · [Display-list fixture](../../wiiu/diagnostics/gx2-solid-display-list/README.md)
- The stock-sized tiled atlas matched linear RGBA on both outputs
  across animation updates. A one-cell upload conversion is feasible.
  Physical sampling time and retirement of gameplay texture updates
  still need measurement. [Tiled atlas fixture](../../wiiu/diagnostics/gx2-tiled-terrain-atlas/README.md)
- RC 63 qualified its prepared-frustum arm through the hosted Cemu
  lifecycle. Its solid stages ran longer in Cemu, so the trial remains
  default-off and follows the larger presentation tests in the
  physical queue. The build also recovers automatic DRS from an
  elevated surface allocation failure and measures discrete model
  preparation phases. [RC 63 evidence](rc63-qualification.md)
- RC 64 draws the stock boat water mask on each view. Matched Cemu runs
  verified the rendered interior, surrounding water, boat persistence
  and full GX2 bulk recovery. The exact package is staged for supervised
  parity, Village and loading checks. [RC 64 evidence](rc64-qualification.md)
- RC 65 skips empty terrain-unload scans and checks common prepared
  state rows without building temporary NBT maps. The matched Cemu
  probe reached Game in 51.538 seconds, down from 54.451. All 32 deadline
  records joined exact HZP3 rows. The physical timing and settled
  section gate are pending. [RC 65 evidence](rc65-qualification.md)
- RC 66 ran the bounded solid terrain list on each independently
  rendered output in Cemu. Both opt-in lists queued cold and warm.
  Matched solid CPU stages ran about 2.0–2.5 ms per view on the stock
  arm and 0.027–0.031 ms on the replay arm. Both lifecycle runs saved,
  resumed Night and recovered the full GX2 bulk heap. Physical cadence
  and active-frame coverage remain open. [RC 66 evidence](rc66-qualification.md)
- RC 67 reuses prepared shape results and borrows collision and density
  keys. Its matched cold Cemu run reached Game in 50.705 seconds and
  tracked about 9.2 MB less peak Rust allocation than RC 66. The exact
  count gate joined all 32 valid Cemu timing samples at 210 sections on
  both outputs. The supervised physical run uses the prepared `174`
  marker and original saved view. [RC 67 evidence](rc67-qualification.md)
- RC 68 measured 1,537 warm replay pairs out of 1,680 exact Cemu
  frames. The separate centered-light arm also matched stock scanout
  pixels on both outputs. The CPU observer joined 24 ticks, including
  20 omission-free frames. `Game::tick` accounted for most of the
  measured Cemu client tick in the settled cohort.
  Native shader and CPU comparisons are staged. [RC 68 evidence](rc68-qualification.md)
- The standalone stock-fog light-packing fixture preserved all pixels on
  both outputs for opaque and cutout terrain, including a second scene
  with sorted translucency. The combined program reduces vertex ALU
  groups from 18 to 17, smooth parameters from four to three and pixel
  registers from five to four. Native efficiency and gameplay coverage
  remain open. [Light-packing fixture](../../wiiu/diagnostics/gx2-light-packing/README.md)
- The 20-byte exact half-position fixture passed 24 Cemu readbacks
  against stock and half24. It keeps the original light word, matches
  both lightmaps on both displays, and detects wrong lane, endian and
  clamp handling. Actual eligible gameplay coverage and native latency
  remain open. [20-byte fixture](../../wiiu/diagnostics/gx2-half20-light/README.md)
- The native 24-byte half-position fixture matched stock RGBA under two
  lightmaps on both outputs. Reversed water quad reuse also matched the
  original sorted draws. Eligible terrain and memory savings in ordinary
  gameplay still need measurement. [Terrain format trials](terrain-format-trials.md)
- The verified archive trial shares one freshly checked descriptor across
  ordinary resource and HUD preparation. The Cemu warm round reached
  gameplay 80.766 seconds sooner and both rounds restored the original
  saved pose and GX2 bulk heap. [Verified archive replay](verified-archive-reopen.md)

- Prioritise bounded CPU/GPU pipelining, verified retirement, independent
  viewport submission, geometry and visibility work, shaders and memory
  access. The RC 38 capture clusters at three combined refresh periods
  at 75% and two at 50%. The next GPU boundary separates completion through
  solid terrain from the rest of each output callback without adding a
  wait. Compare matched views and preserve the stock graphics workload.
  [Independent rendering roadmap](independent-views.md)
- The RC 39 source recipe keeps owner-approved refresh grants durable and
  migrates active legacy grants on refresh. Real Codex host sessions
  verified read-only and all four scopes through pairing, independent
  restart and token refresh. The exact tool audit and RC 41 graphics
  controls are on main. Complete Night, gameplay, revocation and restart
  qualification requires a packaged run. [MCP comparison](../mcp/nightly-parity.md)
- RC 41 measured 8.018 s of duplicate integrated-server CPU preparation
  in Cemu. A separate source branch stages one-time reuse for the same
  resource generation. Compare first entry, warm reopen and peak heap
  with identical archives and cache states. [Handoff experiment](https://github.com/megabytesme/MCHorizonWiiU/blob/codex/loading-cpu-handoff/docs/gx2/loading-performance.md#integrated-server-cpu-handoff-experiment)
- A host-only stock HUD seed restored a 112 MiB atlas byte-for-byte from
  9.53 MB of retained data. The same verified archive descriptor backed
  the rebuilt font, and a replacement at the same path invalidated the
  seed. Cafe needs the corresponding Night lifetime and mapped upload.
  [Stock HUD seed fixture](../../wiiu/diagnostics/stock-hud-seed/README.md)
- The RC 40 package builds with the opt-in terrain retirement path and
  prepared server resource reuse. Night passed the independent Cemu
  display checks. Both saves and the reopen completed. Forward movement
  met a sand block at the archived starting pose. [RC 40 package](rc40-validation.md)
- The Cemu x64 reservation fix passed carry, operand and allocator probes
  in both JIT modes. Exact RC 38 opened one world, played audio and saved
  in multi-core JIT. Warm reopen still panicked, and the scratch emulator
  duplicated the GamePad capture. Use the established forced interpreter
  for sustained replay and independent pixels. [Cemu record](../../wiiu/cemu/RECOMPILER.md)
- RC 41 adds fixed-scale graphics control through authenticated MCP,
  narrower villager texture discovery, a stock Fusion shortcut and the
  opt-in back-face trial. After recovering the partial copy and verifying
  its inputs, the exact `4b` package rendered terrain and HUD on both
  Cemu displays, moved 4.313 blocks backward and passed PCM, save, heap
  recovery and clean exit. [RC 41 package](rc41-validation.md)
- RC 42 includes benchmark control and report access, axis-facing terrain
  ranges, Village trace sequencing, the Cafe SRV adapter and a scratch
  Cemu GamePad MCP capture. The corrected package passed the native build
  and reused the original Codex grant through a saved-world round. The
  configured and paired scales agreed at 100%, 75%, 50% and 75%.
  Two fresh Codex processes reused the same grant after the app restarted.
  The same grant started and cancelled a benchmark with the normal save
  unchanged. The local reports page blocked the next remote launch. A
  fresh interpreter process started the rerun and reached 26 of the
  90 required columns before the harness cancelled. Teardown restored
  the GX2 bulk heap and exited normally. A timed result is still open.
  [RC 42 qualification](rc42-qualification.md)
- RC 43 adds Night profile selection, the CPU handoff and
  an opt-in solid shader specialization, plus authenticated saved-bookmark
  joins. The standalone Cemu control and shader trial matched both full
  outputs with fog enabled and disabled. The profile-refresh path now
  passes the host fixture using the native module layout. The pinned
  native build and both package hashes passed. The exact package passed
  two Cemu saved-world rounds with both displays, 4.313 blocks of movement,
  audio, pose restoration and complete GX2 bulk heap recovery. The CPU
  fork took 0.493 and 0.528 s. The warm Game frame arrived earlier, and
  the later 10-section sample used a different saved pose.
  [RC 43 qualification](rc43-qualification.md)
- RC 44 stages same-client load cancellation, remote return to Home,
  idle Night close and per-run authenticated GX2 profile captures. It also
  drops queued mesh snapshots once a newer revision supersedes them on
  Cafe. The deterministic host fixture reduced stale work from 157 jobs
  to zero and kept the final revisions identical. The pinned source
  assembly and native package verification passed. The exact Cemu
  package reused the prior grant, cancelled an ordinary launch and two
  consecutive scoped benchmark runs, preserved all 26 ordinary save
  files, and closed Night through MCP. Full timed report publication
  and the original Village route still need qualification.
  [RC 44 qualification](rc44-qualification.md)
- RC 45 extends the stock audit to 62 tools, including bookmark changes
  and isolated owner test worlds. The candidate adds the opt-in `4v`
  solid draw plan and `4j` guarded shared HUD submission. The pinned
  native build and package hashes passed. The exact Cemu package reused
  the original four-scope grant, repeated the RC 44 cancellation flow
  and added, edited and removed a test bookmark. The first disposable
  world reached paired terrain below the four-section gate. The save
  barrier then failed because Cemu on Windows could not create the
  temporary player-data directory at that path length. A shorter
  fixture reached paired terrain and wrote its level, region and player
  files. A stale copied credential triggered reuse detection and
  revoked that disposable grant before the graceful-close checkpoint.
  The writer fix passed seven host tests covering recovery and concurrent
  saves.
  [RC 45 qualification](rc45-qualification.md)
- RC 46 extends the stock audit to 63 tools and adds authenticated
  retrieval of completed benchmark captures. The pinned native build
  passed and both package hashes verified. The exact package reopened
  the shorter fixture with the original approved grant from a separate
  disposable installation. Both displays reached terrain and the durable
  save barrier completed. All 26 ordinary save files matched by SHA-256.
  A second reopen and save passed through the same authenticated session.
  A separate interpreter package completed its Title-only report, and
  the original grant retrieved all six capture pages after an application
  restart. The 281,628 reconstructed bytes matched the saved HZP3.
  The stock gameplay workload still needs a complete timed run.
  [RC 46 qualification](rc46-qualification.md)

RC 47 stages shorter Cafe save paths and repeats authorization checks
after blocked Night operations and game reply delivery. The assembled
recipe preserves all 63 stock registrations and scopes. The host
regression rejects a revoked grant after restart and verifies isolation
of a newly paired read-only grant. The native build and package hashes
passed. [RC 47 qualification](rc47-qualification.md)

RC 48 binds MCP benchmark cancellation to its run and registered client.
The same ownership logic passed two live Cemu cancellations and rejected
the preceding run's ID. RC 48 also resolves the pack-defined default
post chain during asset installation. Both authorization host fixtures
and the verified native build passed. [RC 48 qualification](rc48-qualification.md)

## Physical queue

The last deployment receipt records RC 38, profile marker `4`, the controlled
LAN bookmark and the corrected DRS60 probe on a safely ejected card.
No later launch is established. The existing COM3 monitor was recording at
57600 baud, 8N1. Use stills from the HDMI projector outside timing windows.
Verify package hashes and the existing qualification archive binding before
the supervised session. [Detailed queue](post-rc35-queue.md)

- Capture matched fixed-scale and early-TV A/B runs, including Home and
  foreground return. Preserve the original stationary and Village workloads.
- Run the corrected DRS60 diagnostic once. The earlier DRS60 WUHB failed
  before application entry with Wii U error 160-2203 and is retired.
- Replay controlled online-mode join and reconnect with the existing Night
  profile. Capture terrain and movement on both outputs.
- Compare first entry and warm reopen with a verified candidate. Record
  first usable gameplay, stage overlap, save integrity and heap recovery.
- Qualify persisted full-scope MCP trust and the automated workflow after the
  connected candidate covers those operations.
