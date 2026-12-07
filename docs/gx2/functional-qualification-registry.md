# Functional Integration & Qualification Registry

- **Branch**: `antigravity/functional-fixes` (branched from `main` @ `9a3e4b151`)
- **Primary Candidate Build**: `func-primary-r2`
  - `HorizonWiiU.rpx`: `33962627b9f5c536b513ace2f8dbb99266cd18ace91a140f8d316998f4176f3e`
  - `HorizonWiiU.wuhb`: `dbd62d23096f57a5305f3a26ab8cbbc25652aee04156a67f9e94f30ce283a910`
- **Assembled Source**: `/var/tmp/antigravity-overnight-20261207/source` (patches in `patches/antigravity-functional/`)

## 1. Functional Issues, Root Causes, Commits & Verification

| Area | Root Cause | Implementation Commit(s) | Host Tests | Cemu Qualification (`Cemu-v2.6-rc70-4d0a4885.exe`) | Remaining Physical Verification |
|---|---|---|---|---|---|
| **A1/A2. Nintendo `swkbd` lifecycle** | Upstream UI (`pad_menu.rs`, `event_loop.rs`, `platform/cafe.rs`) never forwarded `open_text_input`; `Ime::Commit` appended rather than replacing `swkbd` whole-field edits; `swkbd` lacked GPU overlap drain before `Create`/`AppearInputForm` and ProcUI release cleanup. | `52ad4f3d3` (`a1-swkbd-lifecycle-and-overlap.patch`), `5575efeab`, `b593ee4df` | `horizon-client-input` 209/209, `horizon-client-platform` 16/16, `a1..c2` clean `git apply` | Night & title menu reach `ReadyForHandoff`; Cemu does not faithfully emulate physical `nn::swkbd` UI + `AX` ownership transitions | Physical `nn::swkbd` appear/edit/confirm/cancel/reopen/HOME across all textboxes |
| **A3. Horizon native OSK** | `osk.rs` lacked touch hit-testing (`Keyboard::click`) and `CursorLeft`/`CursorRight`; GamePad touch yielded pad input before OSK; `cafe_viewport` fallback missed title/book/sign clicks. | `f8f8d5947` (`a3-osk-and-text-input-integration.patch`) | `osk::tests` 7/7, `horizon-client-input` 209/209 | Title menu & touch/pad paths verified; end-to-end textbox matrix documented in `docs/gx2/keyboard-textbox-matrix.md` | Physical controller & GamePad touch typing across Realm code, world search, add server |
| **A4. Keyboard type setting** | No Wii U `TextKeyboard::System` choice; Steam keyboard option appeared on Wii U; silent fallback masked `swkbd` failures. | `f8f8d5947` (`a2-keyboard-type-setting.patch`) | `horizon-client-input` 209/209 | Verified in native RPX build (`horizon-client` + `horizon-client-lib` compile clean) | Physical toggle between Horizon Native OSK and Nintendo System Keyboard |
| **A5. Textbox inventory & fixes** | Realm/invite code, world search, add server, and in-game fields traced; touch-to-open-keyboard and `cafe_viewport` routing repaired. | `f8f8d5947` (`a3`), `docs/gx2/keyboard-textbox-matrix.md` | `osk::tests` 7/7, `horizon-client-input` 209/209 | `title-menu` & `f3_debug_overlay` (`fr3`) PASS | Physical walkthrough of every reachable textbox in `keyboard-textbox-matrix.md` |
| **A6. Connected controller names** | `VPAD_CHAN_0` and `KPAD` channels 0..3 lacked distinct device-type labels and hotplug generation tracking. | `0ed9975e9` (`a4-wiiu-controller-identity-and-rumble.patch`), `a57347cb9` (`WPAD_EXT_CORE`) | `vpad_bridge_harness.c` PASS, PPC `-Werror` 0 warnings | Verified with `controller0.xml` in Cemu | Physical hotplug/reconnect/reassignment of GamePad, Pro Controller, Wiimote, Nunchuk, Classic Controller |
| **A7. Controller vibration** | Horizon rumble abstraction was not wired to `VPADControlMotor`/`WPADControlMotor` with bounded durations and disconnect/HOME cancellation. | `0ed9975e9` (`a4`), `b593ee4df` (`c2` `pulse.millis`) | `vpad_bridge_harness.c` PASS | Compiled & linked in native RPX; Cemu has no physical rumble motor feedback | Physical motor pulse, duration, pause/HOME/disconnect cancellation |
| **B1. Wii U loading music stop** | Horizon Night never called `AXInit()`, so Cafe OS `bootSound.btsnd` kept playing until HOME/resume or Minecraft's `CafeAudio::open()`. Added `horizon_wiiu_audio_claim()` on first Night `shell_present` and `horizon_wiiu_audio_shutdown()` at exit. | `ffbd72a58` (`b1-audio-lifecycle.patch`) | `wiiu/pregame` 26/26, PPC `-Werror` 0 warnings | `Horizon AX claimed for app lifecycle (owns=1)` observed in `fr2`, `fr3`, `fv3` before `frame.home.play` | Physical console confirmation that `bootSound.btsnd` stops cleanly when Night appears |
| **B2. Minecraft menu/pre-world audio** | `run_cafe_mixer` slept 3 ms unconditionally without checking queued SPSC blocks, causing scheduler underruns. Added `horizon_wiiu_audio_queued()` to top up 4 blocks (~12 ms). | `fa70dac74` (`b2-cafe-audio-mixer.patch`) | PPC `-Werror` 0 warnings | Compiled & linked; Cemu audio backend Cubeb/XAudio2 initialized without fault markers | Physical TV/GamePad menu music & click sound verification |
| **B3. Default Horizon servers** | Wii U did not invoke `horizon_official_servers::update()` (`Horizon Official` -> `play.playhorizon.dev`) or Night `Store::ensure_default_servers` migration. | `9800976cd` (`b3-default-official-servers.patch`) | `horizon-official-servers` 3/3, `wiiu/pregame` 26/26 | Compiled & linked; zero fault markers | Physical check of server list on fresh & existing profiles without modifying user entries |
| **B4/B5. F3 toggle & desktop parity** | Added persistent `debugOverlay` option + Camera radial slot 6 toggle + `horizon_wiiu_memory_snapshot` (MEM1/MEM2) + accurate Espresso CPU / Latte GX2 GPU / 59.94 Hz / render scale telemetry (500 ms throttle, no GPU drain). | `030b10b55` (`b4`, `b5`) | `debug_overlay` 13/13, PPC `-Werror` 0 warnings | `f3_debug_overlay` toggled cleanly in `fr3` (`f3-toggled-tv.png` `1920x1080`, `f3-toggled-gamepad.png` `854x480`) | Physical visual check of F3 overlay readability on TV & GamePad |
| **C. Issue #5 & App-Root Isolation** | Reviewed GitHub issue #5 (`docs/gx2/cemu-issue5-review.md`, Cemu MPL-2.0); audited SD data-dir collisions (`docs/gx2/wiiu-data-dir-audit.md`) and implemented `argv[0]` `<app_root>` resolution + primary P3-T8 defaults. | `5690e7054`, `8894c7832`, `05ab7f717` (`c1`), `8807df3bd`, `80d43cff8` (`a4b`, `c3`) | `test_gx2_cemu_*.py` 14/14, `app_root_test.c` PASS, `check_public_tree.py` PASS | `fv3` Village `rc=0` PASS (`omitted_passes=0x0`, `MEM1=tv_cbdb active`, `ReZ=active`, `grouped solid cache active`, `retired_and_freed`, `bulk_free=234880920`, `procui.closed`, `coreinit.exit(0)`; Cemu software flight `eligible_terrain_fraction=0.368`, `meets_terrain_coverage_target=false`) | Physical dual-install test (`HorizonWiiU` vs `HorizonWiiUExperimental` isolated saves & accounts) |

## 2. Primary Candidate Defaults (`HorizonWiiU` on `main`)

Enabled by default without requiring manual `.enable` marker files (overridable via `<app_root>/<name>.disable`):
- `gx2-grouped-opaque`, `gx2-tiled-atlas`, `gx2-visgraph-cull`
- `gx2-world-setup-flush`, `gx2-tv-post-submit-flush`, `gx2-core-pin`
- `gx2-rez-terrain`, `gx2-frame-overlap`, `gx2-overlap-screen-effects`
- `gx2-mem1-tv-cbdb`, `gx2-grouped-solid-cache`, `gx2-hud-view-lanes`, `gx2-screen-overlays`
- `gx2-worker-nice` (adaptive readiness-aware worker priority guard, overridable via `gx2-worker-nice.disable`)

Opt-in / Experimental (off by default, behind `<app_root>/<name>.enable`):
- `gx2-profile.enable` (diagnostic HZP profiler)
- `gx2-mem1-all-cbdb.enable`, `gx2-overlap-defer-flip.enable`, `gx2-opaque-backcull.enable`, `gx2-clear-fog.enable`

## 3. Physical Testing Status & Defect Resolution (2026-12-07)

Evidence source: owner physical Wii U test report + COM7 serial capture `serial-00000001.jsonl` (1,560 records, `2026-12-07T15:12:32Z`).

### Passed on Physical Hardware (Preserved)
- Loading music stops when Night appears: **PASS**
- Existing worlds and account remain available (isolated Primary/Experimental roots): **PASS**
- Nintendo keyboard appears, edits, and confirms text: **PASS**
- Realm code, world search, and add-server textboxes: **PASS**
- Keyboard type selection persists: **PASS**
- Correct controller names and Nintendo glyphs: **PASS**
- Controller vibration and cancellation: **PASS**
- Leaving world/server returns to Minecraft menu: **PASS**
- HOME/resume, save, and clean exit: **PASS**

### Partial / Defects Fixed on `antigravity/functional-fixes` (Awaiting Physical Retest)
| Priority | Defect | Root Cause & Fix | Verification |
|---|---|---|---|
| **P1** | Experimental 6+ min loading (`ui.atlas_decode=384.88s`, `archive_opens=0`) | `horizon-data.bin` `guest_root` was bound to `HorizonWiiU` instead of `HorizonWiiUExperimental`. Rebound via `tools/rebind_cafe_prepared_archive.py`. | `--check --payload-from` verified (`ba7d907b...`, 23,148 entries) |
| **P2** | Crash exiting during loading (`GX2DrawDone` in `Gx2LoadingPresenter` drop) | `ProcUIDrawDoneRelease()` called `GX2Shutdown()` before presenter drop; `cafe_host.c` also omitted foreground callback registration. Added `gx2_foreground_active` tracking + flanking `PROCUI_CALLBACK_RELEASE` drain. (`d2-gx2-teardown-safety.patch`) | `wiiu/gx2_terrain/tests/buffers.c` PASS, CMake/LTO build PASS |
| **P3** | Nintendo `swkbd` reopen failed (`result=-7`) | `close_form()` stopped `Calc()`/`Draw*()` before `State::FadeOut` reached `State::Hidden`. Kept `Calc()`/`Draw*()` pumping until `Hidden` + bounded `wait_until_hidden()`. (`d3-swkbd-reopening.patch`) | CMake/LTO build PASS |
| **P4** | Horizon OSK touch offset | `pad_osk_click` passed `gui_size()` instead of `Ui::ui_space` logical coordinates. Added `Ui::ui_space` + `gui_metrics()` routing. (`d4-osk-touch-mapping.patch`) | `osk::tests` 8/8 PASS |
| **P5** | Official server exit to Night (`HORIZON_HUD_INVALID`) | `Gx2LoadingPresenter::new_embedded(16_384)` capped HUD vertices at 16,384. Raised initial capacity to 32,768, added dynamic growth up to 262,144 + `hud_views` fallback. (`d5-hud-batch-capacity.patch`) | CMake/LTO build PASS |
| **P6** | ~23–30s freeze on Game handoff (`SoundRegistry::load` + `rest_loader`) | Moved audio/language prep off main thread (`cafe-audio-prep`) and waited non-blockingly on `rest_loader.ready()` while keeping `LoadingHost`/`ProcUI` responsive. (`d6-nonblocking-game-handoff.patch`) | Cemu `title-menu` PASS (`42s` cold startup, responsive) |
| **P7a** | F3 FPS frozen in world; Horizon official FPS & graph overlays missing | `CafeGameSession::frame` bypassed `self.fps` and `self.frame_graph.record(...)` updates. (`d7a-cafe-fps-and-graph-overlay.patch`) | Cemu `f3_debug_overlay` PASS (`f3-toggled-tv.png` live FPS/frame/cpu) |
| **P7b** | In-game debug crosshair missing | `frame.debug_crosshair` was gated in `unsupported_world_passes` (`0x100`). Added `outline` 3-axis debug crosshair rendering. (`d7b-debug-crosshair.patch`) | CMake/LTO build PASS |
| **P8** | Single-player chunk-generation stuttering (`paired_hz=2.78–4.88`, `redraw_ms=284.7`) | `gx2-worker-nice` adaptive priority guard was opt-in (`gx2-worker-nice.enable`), leaving `STREAM`/`MESH`/`CHUNK_DECODE` at priority 16 competing with `INTEGRATED_TICK`. Enabled by default (`gx2-worker-nice.disable` opt-out). (`d8-default-adaptive-worker-nice.patch`) | Cemu log confirms `worker priority guard enabled (adaptive)` |
| **Host** | Host test compile errors (`remote_chunks.rs`, `world_loading.rs`) | Gated `pin_chunk_decoder_thread` under `#[cfg(target_os = "cafe")]` and supplied `saved_settings=None` in `mod_terrain` test. (`d9-host-test-compile-fixes.patch`) | `horizon-client --lib --no-run`, `osk::tests` 8/8, `debug_overlay` 13/13, `horizon_wiiu_platform` 29/29, `test_gx2_cemu_*.py` 14/14, `check_public_tree.py` PASS |

### Outstanding Physical Verification
- Full physical retest of Priorities 1–8 on Wii U hardware (Primary + Experimental).
- Local multiplayer `MP-01`..`MP-05` qualification on `antigravity/local-multiplayer`.
