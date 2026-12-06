# Wii U Native Performance Programme: Session Handover (6 December 2026)

This handover enables a completely fresh Antigravity session to begin **Phase 3** without rereading Phase 1/Phase 2 conversation logs.

- **Permanent Performance History:** [physical-performance-history.md](physical-performance-history.md)
- **Performance Roadmap:** [performance-roadmap.md](performance-roadmap.md)
- **Active Goal:** [active-goal.md](active-goal.md) · [active-goal.json](active-goal.json)
- **Phase Registries:** [antigravity-phase1-registry.md](antigravity-phase1-registry.md) · [antigravity-phase2-registry.md](antigravity-phase2-registry.md)

---

## 1. Mission, Status & Constraints

- **Objective (ACTIVE & UNMET):** Sustained physical native Wii U single-player gameplay at **60 FPS (`<= 16.67 ms`) and beyond**, with independently rendered TV + GamePad outputs, stock **Full Performance** graphics (`fixed 75%`, `1440×809` + `641×360`, RD 6, SD 5, DRS off, `omitted_passes=0x0`), `~20 TPS`, sub-60 s loading, stable memory/saves, and Village/traversal integrity.
- **Demonstrated in Phase 2 (`P2-T7`):** **`48.188` paired/s** (`20.752 ms`/pair, `16.89 ms` median, `34.18 ms` P95, `39.03 ms` P99, `11.997 ms` GX2 27 MHz GPU interval, `5.432 ms` `gx2_wait`, `19.994 TPS`) on settled `146`-section Village. **30 FPS and 40 FPS paired-throughput milestones are demonstrated in the tested scene; sustained 60 FPS is NOT yet achieved.**
- **Outstanding Qualification Gaps:**
  - Unique physical scanout cadence (paired submissions ≠ independently verified unique scanouts).
  - Heavier scenes (`200+` sections) & active Village traversal.
  - Broader conservative visibility (`visgraph_cull`) correctness across varied biomes/caves/structures.
  - Resolving `160-2200` on `opt-level=2`, fixing `worker-nice` TPS starvation, sub-60 s loading, automatic DRS (`30`/`60` Hz), and online mode.
- **Holds & Deferrals:**
  - **Security & authentication hold:** Keep authentication/permission/security changes on hold for separate review.
  - **Splitscreen deferred:** Keep splitscreen-exclusive work deferred until single-player gameplay is thoroughly optimised.
  - **Paused Codex programme:** Do not initiate competing engineering work in `C:\dev\personal\MCHorizonWiiU-canonical` (`main`).

---

## 2. Git State, Branch Topology & Commit Workflow

- **Worktree:** `C:\dev\personal\MCHorizonWiiU-antigravity`
- **Canonical Checkout (do not modify):** `C:\dev\personal\MCHorizonWiiU-canonical` (`main` @ `2d420f904`, tracks `origin/main` at `https://github.com/megabytesme/MCHorizonWiiU.git`)
- **Engineering Branches (local-only, NOT pushed to `origin`):**
  - `antigravity/native-performance-phase1` @ `aa2dcbcfb` — Preserved Phase 1 checkpoint (`23.877` paired/s + `HorizonReZ` diagnostic).
  - `antigravity/native-performance-phase2` @ `83fe6d9a1` (plus Phase 2 patch-export & handover commits on top) — **Begin Phase 3 by branching from the final handover `HEAD` on `antigravity/native-performance-phase2`** (check `git -C C:\dev\personal\MCHorizonWiiU-antigravity rev-parse HEAD`).
- **Git History Audit Findings:**
  - Phase 1 started with a large combined staging commit (`2f786f5b9`, `4,908` insertions) followed by 8 atomic fix/qualification commits (`ba71a24c8`..`aa2dcbcfb`).
  - Phase 2 (`2880e10d3`, `cbdfef4d1`, `83fe6d9a1`) committed `tools/`, `wiiu/diagnostics/gx2-mem1-probe/`, and `docs/gx2/antigravity-phase2-registry.md`, while the native source changes lived in WSL `/var/tmp/antigravity-phase2-20261205/source`.
  - Original verified refs (`aa2dcbcfb`, `83fe6d9a1`) were **preserved unchanged** (no force-push/history rewrite). The WSL Phase 2 source diffs were exported cleanly into five logical patches under `patches/antigravity-phase2/` (`01-rez-gameplay-integration.patch`, `02-mem1-heap-ownership-and-surfaces.patch`, `03-frame-overlap-and-lifecycle.patch`, `04-profiler-ring-and-worker-nice.patch`, `05-cargo-phase2-opt2-profile.toml`).
- **Mandatory Future Commit Workflow (Phase 3+):**
  1. Implement **one** coherent optimisation, feature, or correctness fix.
  2. Run appropriate focused host/unit tests.
  3. Commit the change with a descriptive message (never mix unrelated renderer, infra, docs, and physical qualification; export WSL native changes to tracked `patches/`).
  4. Keep unqualified experiments **default-off** behind independent `gx2-*.enable` markers.
  5. Perform broader Cemu/integration qualification at boundaries.
  6. Record physical qualification in a separate evidence commit.
  7. Revert or keep unsuccessful experiments default-off/experimental.

---

## 3. Build Toolchain, WSL, Cemu & Physical Test Environment

- **Native Toolchain:** Reconstructed Cafe `1.1.1` (`/var/tmp/mchorizon-rc70-toolchain-1.1.1/environment.sh`), 32 Cargo jobs.
- **WSL Source Directories (check VHD free space before new builds — do not overwrite Phase 1/2 directories):**
  - Phase 1: `/var/tmp/antigravity-phase1-20261204/source`
  - Phase 2: `/var/tmp/antigravity-phase2-20261205/source`
  - Build script pattern: `source /var/tmp/mchorizon-rc70-toolchain-1.1.1/environment.sh && bash <port-source>/tools/build_cafe_game_isolated_candidate.sh --supervise --hosted-nightly <new-output-dir> --source <source> --inputs <overlays>`
- **Cemu Qualification:** `Cemu-v2.6-rc70-4d0a4885.exe` (`--cpu-mode multi`), fixed `75%`, `gx2-screen-overlays.enable=1` (`omitted_passes=0x0`), verify distinct TV (`1920×1080`) + GamePad (`854×480`) PNGs, `hosted save barrier completed`, `bulk_free=234880920`, and `coreinit.exit(0)`.
- **Package Identities (SHA-256):**
  - **Successful Phase 2 (`phase2-oz`):** WUHB `26fd6736ee51211ed24cb019f11e04a2f8813fa5f8c65a4f01afb613c69c9f73`, RPX `9f7247b49efd4c0587f1b274082f6bb0a5a6cbca36f942a7184caa3e5d9935f6`.
  - **Boot-Failed `phase2-opt2`:** WUHB `91e6293c9502a1d7f30222525d2f351b2382f13439f3dbcc9401232a59ca800a`, RPX `70e040f6561787403a5a21b98166d9833b5798bcae9e8348f7f25d812e9589bb`.
  - **Verified RC 70 Rollback (preserve untouched):** `G:\wiiu\apps\HorizonWiiU\HorizonWiiU.wuhb.rc70-pre-quad-20261204` (`b97e7de16f8c4888927e8a8f9f3abeb8e3bf578179f727294acf47bb6f472d29`).
- **Current SD Card State (`G:\wiiu\apps\HorizonWiiU\`):**
  - Active `HorizonWiiU.wuhb` = `phase2-oz` (`26fd6736...`).
  - Active markers (`P2-T7` combined winners): `gx2-profile.enable` (`4`), `gx2-screen-overlays.enable`, `gx2-grouped-opaque.enable`, `gx2-tiled-atlas.enable`, `gx2-visgraph-cull.enable`, `gx2-world-setup-flush.enable`, `gx2-tv-post-submit-flush.enable`, `gx2-core-pin.enable`, `gx2-rez-terrain.enable`, `gx2-frame-overlap.enable`, `gx2-mem1-tv-cbdb.enable`.
- **Serial & Artifacts:**
  - `COM7` at `57600` baud via `migrated-settings_serial-monitor` (`serial_status`), raw captures under `%LOCALAPPDATA%\Packages\MegaBytesMe.SerialCOMMonitor_wvm5akn7tsasc\LocalState\captures\<uuid>\`.
  - Archived Phase 2 evidence & `analysis.json`: `C:\dev\personal\MCHorizonWiiU-artifacts\antigravity-phase2-20261205\physical\p2-t{1..7}-*\`.
  - Analysis tools: `tools/phase1_physical_analyze.py`, `tools/phase2_spike_analyze.py`, `tools/phase2_code_heap_audit.py`.

---

## 4. Source Architecture, Switches & Correctness Invariants

| Feature | Switch (`gx2-*.enable`) | Primary Source Files | Key Invariants |
|---|---|---|---|
| **Grouped opaque + no-kill** | `gx2-grouped-opaque` | `wiiu/gx2_terrain/{terrain.c,src/lib.rs}`, `wiiu/loading_host/lib.rs` | `db_shader_control=0x10` for opaque; cutout uses `alpha_test` |
| **Tiled terrain atlas** | `gx2-tiled-atlas` | `wiiu/loading_host/lib.rs`, `terrain.c` | `1d_thin1` `2046×2772` (`pitch=2048`), live dirty-rect patching |
| **VisGraph culling** | `gx2-visgraph-cull` | `wiiu/loading_host/cave_visibility.rs`, `crates/horizon-client-render/src/gfx/occlusion.rs` | `connectivity_only` (`sees_camera=0`); broader scene parity pending |
| **Explicit GPU flushes** | `gx2-world-setup-flush`, `gx2-tv-post-submit-flush` | `wiiu/loading_host/loading_host.c` | `GX2Flush()` after world setup & TV submit |
| **Core pinning** | `gx2-core-pin` | `wiiu/loading_host/worker_schedule.{c,h}` | `main=core1`, `server=core0`, `workers=cores0+2` |
| **Re-Z terrain** | `gx2-rez-terrain` | `wiiu/gx2_terrain/{terrain.c,terrain_rez.h,src/lib.rs}` | `db_shader_control=0x00000070` on cutout draws (`eligible_draws=222`) |
| **Bounded 1-frame overlap** | `gx2-frame-overlap` | `wiiu/loading_host/{loading_host.c,lib.rs}`, `wiiu/loading_app/main.c` | `<= 1` frame in flight; `horizon_loading_host_drain_overlap()` before custom-pack `terrain_animation.update()`, `flush_retired()`, and in `app_released()` + flanking `PROCUI_CALLBACK_RELEASE` (`150`/`50`) |
| **TV MEM1 surfaces** | `gx2-mem1-tv-cbdb` | `wiiu/loading_host/world_scale.{c,h,rs}` | Verifies `MEM_EXPANDED_HEAP_TAG` + `MEM_BASE_HEAP_MEM1`; retires & frees on destroy/release |
| **Profiler ring (`CAPACITY=8192`)** | `gx2-profile` (`4`) | `wiiu/loading_host/gx2_profile.{c,h}` | Retains `136.5 s` @ 60 FPS (`+1.44 MiB` `.bss`, `0` code-heap cost) |

---

## 5. Exact Phase 3 Technical Starting Points & Next Qualification

1. **Spike Attribution (Offline First — No Build Needed):**
   - Run `tools/phase2_spike_analyze.py` on `p2-t7-combined-winners` (`7,928` retained frames) to pinpoint what drives `P95=34.18 ms` / `P99=39.03 ms` / `max=70.76 ms` above the `16.89 ms` median.
2. **Worker-Priority Fix (`wiiu/loading_host/worker_schedule.c`):**
   - Defect: `apply_priority_if_enabled()` only checks `role == HORIZON_SCHEDULE_ROLE_MAIN`, demoting `HORIZON_SCHEDULE_ROLE_INTEGRATED_TICK` from `16` to `20` (`HORIZON_BACKGROUND_PRIORITY`).
   - Fix: Exempt `HORIZON_SCHEDULE_ROLE_INTEGRATED_TICK` (and verify other deadline-critical roles) so only background workers drop to `20`.
3. **Code-Heap Overflow (`160-2200` / `-470084`):**
   - Physical failure in `LiSetupOneRPL(usb_mic)` (`ZLIB_UncompressFromStream`): `used 482:67065536, free 1:30976`, `needed 0x04020000` vs `64 MiB` (`0x04000000`) ceiling (`~128 KiB` over).
   - Static headroom estimates (`5.407 MiB`) did **not** predict bootability. Re-narrow `patches/antigravity-phase2/05-cargo-phase2-opt2-profile.toml` by dropping 1–2 non-hot crates back to `-Oz` (aim for generous margin `>> 128 KiB`), then prove physical boot before measuring CPU speedup on `redraw` (`9.686 ms`) / `submit` (`4.707 ms`).
4. **Both-Output MEM1 Capacity (`wiiu/loading_host/world_scale.c`):**
   - Current TV MEM1 allocation: `13,516,780 B` free -> `tv_depth` (`4,700,160 B`) + `tv_color` (`4,700,160 B`) -> `4,112,364 B` free (`4,110,336 B` largest aligned).
   - Check aligned byte requirements for fixed-75% GamePad (`641×360`) color + depth buffers against `4,112,364 B` before considering any larger WHB memory layout change.
5. **Minimal Next Physical Qualification Strategy:**
   - Test one change at a time on top of `P2-T7` (`phase2-oz` + `BASE + Re-Z + Overlap + MEM1`), using `Hydrogen Medium` for routine qualification (escalating to `Neon High` only for deep native defects): (a) fixed `worker-nice` (`TPS >= 19.9` + `P95` reduction), (b) narrowed `opt-level=2` bootability + isolated `game_ms` delta, (c) GamePad MEM1 if capacity fits.
