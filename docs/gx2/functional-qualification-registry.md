# Functional Integration & Qualification Registry

- **Branch**: `antigravity/functional-integration` (branched from `antigravity/native-performance-phase3` @ `b835ae0cd`)
- **Primary Candidate Build**: `func-primary`
  - `HorizonWiiU.rpx`: `37,733,295 B` (`26ec58cfd9089a5d6cb457564b0716d986465ff177c372c05e855d182f53f55d`)
  - `HorizonWiiU.wuhb`: `37,734,284 B` (`b9532aa365c41455b314319513dcf3d36c1a58f5aa110b2db78c642e3039d3bb`)
  - Code-heap audit (`tools/phase2_code_heap_audit.py`): `passes_headroom_gate=true`, `true_physical_headroom_kib=282.19` (`+288,960 B` below `phase2-oz`, `+726,080 B` above `usb_mic` ceiling)
- **Assembled Source**: `/var/tmp/antigravity-overnight-20261207/source` (reproducible via `tools/apply_antigravity_patches.sh`)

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
| **C. Issue #5 & App-Root Isolation** | Reviewed GitHub issue #5 (`docs/gx2/cemu-issue5-review.md`, Cemu MPL-2.0); audited SD data-dir collisions (`docs/gx2/wiiu-data-dir-audit.md`) and implemented `argv[0]` `<app_root>` resolution + primary P3-T8 defaults. | `5690e7054`, `8894c7832`, `05ab7f717` (`c1`), `8807df3bd` | `test_gx2_cemu_*.py` 14/14, `app_root_test.c` PASS, `check_public_tree.py` PASS | `fv3` Village FULL PASS (`omitted_passes=0x0`, `MEM1=tv_cbdb active`, `ReZ=active`, `grouped solid cache active`, `retired_and_freed`, `bulk_free=234880920`, `procui.closed`, `coreinit.exit(0)`) | Physical dual-install test (`HorizonWiiU` vs `HorizonWiiUExperimental` isolated saves & accounts) |

## 2. Primary Candidate Defaults (`HorizonWiiU` on `main`)

Enabled by default without requiring manual `.enable` marker files (overridable via `<app_root>/<name>.disable`):
- `gx2-grouped-opaque`, `gx2-tiled-atlas`, `gx2-visgraph-cull`
- `gx2-world-setup-flush`, `gx2-tv-post-submit-flush`, `gx2-core-pin`
- `gx2-rez-terrain`, `gx2-frame-overlap`, `gx2-overlap-screen-effects`
- `gx2-mem1-tv-cbdb`, `gx2-grouped-solid-cache`, `gx2-hud-view-lanes`, `gx2-screen-overlays`

Opt-in / Experimental (off by default, behind `<app_root>/<name>.enable`):
- `gx2-profile.enable` (diagnostic HZP profiler)
- `gx2-worker-nice.enable` (pending Phase 4 cold-spawn/traversal qualification)
- `gx2-mem1-all-cbdb.enable`, `gx2-overlap-defer-flip.enable`, `gx2-opaque-backcull.enable`, `gx2-clear-fog.enable`
