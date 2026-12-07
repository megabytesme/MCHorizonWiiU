# Wii U Local Multiplayer Architecture & Qualification Registry

- **Branch**: `antigravity/local-multiplayer` (based on `antigravity/performance-phase4` @ `2ac9e7552`)
- **Reference Assembled Source**: `/var/tmp/antigravity-overnight-20261207/source` (read-only)
- **Activation Gate (Default OFF)**:
  - `Extras::local_multiplayer` (`localMultiplayer:false` in `horizon-extras.txt`)
  - Environment override: `HORIZON_WIIU_LOCAL_MULTIPLAYER=1` (`0` forces off)
  - App-root marker file: `<app_root>/local-multiplayer.enable`
  - **Single-Player Preservation Invariant**: When disabled (default), `CafeGameSession::multiplayer` remains `None`, `KpadBank` polling is skipped, `MultiViewPassPlan::bypass_to_single_player` routes directly to the stock Phase 4 `Gx2LoadingPresenter::present_frame` path, and zero extra MEM1/MEM2 allocations occur.

## 1. Upstream Horizon Split-Screen Audit & Wii U Adaptation

Upstream Horizon (`crates/horizon-client/src/game/runtime/split/`) implements one-process local multiplayer using:
- A host `Game` (P1) and boxed guest `Game` instances (`split/players.rs:start_guest`) sharing `Resources`, `PackResources`, `Audio::share(seat)`, and P1's in-memory integrated server (`integrated.join_split` / `leave_split`).
- Desktop window management (`split/windows.rs`) + `wgpu` offscreen surfaces composited per window (`split_layout.rs` up to 16 seats) + `PadRouter` allowing P1 to give up its controller (`Give Up Pad`).

On Wii U (Cafe OS / Espresso / Latte GX2), the smallest practical adaptation for **1–5 independent local players** makes five targeted platform changes while reusing upstream's shared-resource and integrated-server model:

| Concern | Upstream Desktop Split-Screen | Wii U Local Multiplayer Adaptation |
|---|---|---|
| **Player 1 Controller** | First controller used; may release via `Give Up Pad` | **Permanently pinned to Wii U GamePad (`VPAD_CHAN_0`, slot 0)**; `SeatManager::try_reassign_p1` rejects any external controller reassignment by construction. |
| **Players 2–5 Controllers** | Desktop `gilrs` `PadRouter` | External `KPAD` channels `0..3` (`slots 1..=4`: Wii U Pro Controller, Classic Controller, Wii Remote + Nunchuk, Wii Remote) via `horizon_wiiu_kpad_read` with tight chronological button history, neutral rearming, and independent per-slot `WPADControlMotor` rumble. |
| **Display Topology** | Arbitrary OS windows / monitors | Fixed dual-display hardware: **DRC (`854x480`) always renders P1**; **TV (`1920x1080` or `1280x720`) renders 1–4 viewports** with configurable optional GamePad-player TV view (`localMultiplayerGamepadOnTv`, automatically disabled/unavailable when 4 external TV players fill all 4 TV quadrants). |
| **GX2 Multi-View Rendering** | Per-player `wgpu` offscreen renderers | Single shared `Gx2LoadingPresenter` (`HorizonGx2Terrain` atlas + shared resident `sections` + shared `HorizonGx2Hud` atlas) drawing directly to WHB TV & DRC targets (**0 extra MEM1 surfaces**), per-view `TerrainProjection` & frustum culling, per-view `GX2SetViewport` + `GX2SetScissor`, depth clear between TV viewports, and up to 5 `HorizonHudViewLanes` with verified direct fallback. |
| **Text Input (`swkbd`)** | Independent per-window IME / OSK | Global `SwkbdCoordinator` lock around CafeOS `nn::swkbd` (hardware GamePad singleton): committed/cancelled results deliver exclusively to the owning seat; concurrent requests from other players cleanly return `BusyFallbackToOsk` and open Horizon's per-player native OSK inside their own viewport. |

## 2. Portable Patch Series (`patches/antigravity-multiplayer/`)

All four patches apply cleanly in sequence onto the read-only assembled reference tree (`/var/tmp/antigravity-overnight-20261207/source`) via `tools/apply_antigravity_patches.sh <src> --multiplayer`:

| # | Patch File | Scope | SHA-256 |
|---|---|---|---|
| 01 | `patches/antigravity-multiplayer/01-wiiu-kpad-input-and-seat-controller-routing.patch` | `wiiu/platform/src/{vpad_bridge.h,vpad_bridge.c,lib.rs}`: `horizon_wiiu_kpad_read`, `horizon_wiiu_kpad_reset_channel`, Pro/Classic/Nunchuk/Wiimote normalization, chronological button history, `KpadBank`, `ControllerSnapshot::info_for_slot`. | `0495c32bd611a3f1f5488b5a7557ff4a0712f4a201ac7bf352cca91ced5ddadb` |
| 02 | `patches/antigravity-multiplayer/02-wiiu-local-multiplayer-policy-layout-and-swkbd.patch` | `crates/horizon-client-render/src/{wiiu_multiplayer.rs,lib.rs,extras.rs}`, `crates/horizon-client/src/client_lib.rs`, `crates/horizon-client/assets/horizon/lang/en_us.json`: default-off switch, `SeatManager`, TV+DRC layout solver & HUD scaling, `SwkbdCoordinator`, `evaluate_memory_budget`, translation keys. | `e86fb9243c86cd05aaa8287d40c28b47bf11b34378d1ffa5684bdb3ef0b75ad4` |
| 03 | `patches/antigravity-multiplayer/03-gx2-multi-view-renderer.patch` | `wiiu/loading_host/{loading_host.h,loading_host.c,multi_view.rs,hud_views.rs,lib.rs}`: GX2 viewport/scissor & depth-only target clear helpers, `MultiViewPassPlan`, 2–5 `HorizonHudViewLanes` activation, `Gx2LoadingPresenter::present_multi_view` with single-player bypass. | `432ca90386576634a01e4d3aed4d9d44805ba0e5651bafcecdf237ade438896c` |
| 04 | `patches/antigravity-multiplayer/04-cafe-multiplayer-session-and-host-integration.patch` | `crates/horizon-client/src/platform/{cafe_multiplayer.rs,cafe.rs}`, `wiiu/loading_app/src/lib.rs`: `CafeMultiplayerSession`, boxed guest lifecycle sharing `Resources`/`PackResources`/`Audio`/integrated server, `SeatEventLoop`, host `KpadBank` & `SwkbdCoordinator` wiring. | `6da8aeb79e53a7d2aac4faf70f12610be3711c99097931c1e5288f5201c48168` |

## 3. Controller Binding, Display Layouts & HUD Scaling Matrix

### Controller Binding Invariants
- **Seat 0 (P1)**: `VPAD_CHAN_0` -> hardware slot `0` (`Wii U GamePad`). Permanently pinned; never reassigned to KPAD.
- **Seat 1 (P2)**: `KPAD` channel `0` -> hardware slot `1` (Pro Controller / Classic Controller / Wiimote+Nunchuk / Wiimote).
- **Seat 2 (P3)**: `KPAD` channel `1` -> hardware slot `2`.
- **Seat 3 (P4)**: `KPAD` channel `2` -> hardware slot `3`.
- **Seat 4 (P5)**: `KPAD` channel `3` -> hardware slot `4`.
- Rumble pulses dispatch strictly to each seat's hardware slot (`VPADControlMotor` for slot 0, `WPADControlMotor(slot - 1)` for slots 1–4); disconnect/HOME/focus-loss/leave immediately stops the affected slot.

### TV + GamePad Layout Matrix (1080p TV `1920x1080` / 720p TV `1280x720`, GamePad `854x480`)

| Total Players | External KPAD Players | `gamepad_on_tv` Option | GamePad (`854x480`) | TV Viewports (1080p) | TV Viewports (720p) | Auto GUI Scale (TV / DRC) |
|---|---|---|---|---|---|---|
| **1** | 0 | N/A (solo fast path) | P1 (`854x480`) | P1 full (`1920x1080`) | P1 full (`1280x720`) | 4 (1080p) / 3 (720p) / 2 (DRC) |
| **2** | 1 (P2) | Off (GamePad-only) | P1 (`854x480`) | P2 full (`1920x1080`) | P2 full (`1280x720`) | 4 / 3 / 2 |
| **2** | 1 (P2) | On | P1 (`854x480`) | V: 2×`960x1080` or H: 2×`1920x540` | V: 2×`640x720` or H: 2×`1280x360` | 2–3 / 1–2 / 2 |
| **3** | 2 (P2–P3) | Off | P1 (`854x480`) | V: 2×`960x1080` or H: 2×`1920x540` | V: 2×`640x720` or H: 2×`1280x360` | 2–3 / 1–2 / 2 |
| **3** | 2 (P2–P3) | On | P1 (`854x480`) | 3-way (`1920x540` + 2×`960x540`, or tall-left, or 3-col) | 3-way (`1280x360` + 2×`640x360`) | 2 / 1 / 2 |
| **4** | 3 (P2–P4) | Off | P1 (`854x480`) | 3-way (P2–P4) | 3-way (P2–P4) | 2 / 1 / 2 |
| **4** | 3 (P2–P4) | On | P1 (`854x480`) | 4 quadrants (`960x540` each: P1, P2, P3, P4) | 4 quadrants (`640x360` each) | 2 / 1 / 2 |
| **5** | 4 (P2–P5) | **Forced Unavailable** | P1 (`854x480`) | 4 quadrants (`960x540` each: P2, P3, P4, P5) | 4 quadrants (`640x360` each) | 2 / 1 / 2 |

Every viewport guarantees `rect.width / gui_scale >= 320` and `rect.height / gui_scale >= 240`, pixel-exact TV area partition (`sum(w*h) == tv_w * tv_h`), and zero inter-quadrant overlap.

## 4. Measured MEM1 / MEM2 Budgets & Safe Fallback Policy

| Resource | Wii U Hardware / App Budget | Single-Player (1 View) | Multi-View (2–5 Views) | Safe Fallback |
|---|---|---|---|---|
| **MEM1 Foreground Arena** | 32 MiB total (~20 MiB WHB scan+depth, ~12 MiB free) | `WorldScale` optional `gx2-mem1-tv-cbdb` | **0 extra MEM1 color/depth surfaces** (`use_direct_whb_targets = true`; renders directly into WHB TV & DRC buffers per viewport) | Automatic direct-WHB bypass whenever `total_players > 1`. |
| **MEM2 Bulk Heap** | 224 MiB (`BULK_HEAP_BYTES` in `wiiu/loading_app/memory.c`) | ~235 MiB free reported in `fv3` | Reserves **48 MiB** safety floor (`SAFE_BULK_RESERVE_BYTES`) + **24 MiB** estimated per boxed guest `Game` (`ESTIMATED_GUEST_GAME_BYTES`). | `evaluate_memory_budget` rejects additional joins cleanly (`JoinRejectedLowMemory`) before OOM; caps render distance progressively (2p: <=5, 3–4p: <=4, 5p or <72 MiB free: <=3). |
| **Shared Terrain Residency** | Single shared `sections` map in MEM2 | 64 MiB cap | Shared across all views (nearby players reuse identical GPU vertex buffers): 48 / 44 / 40 / 36 MiB caps for 2 / 3 / 4 / 5 players. | Bounded eviction under shared residency budget. |
| **HUD View Lanes** | `HorizonHudViewLanes` (`16384 * 40 B` = 640 KiB/view) | 2 views (~1.25 MiB) | `2..=5` views (up to ~3.125 MiB for 5 views). | Automatic per-view fallback to verified direct `hud.draw_batch_to` if lane allocation fails. |

## 5. Automated Host & Cross-Compilation Verification Results

| Verification Check | Command / Harness | Result |
|---|---|---|
| **Clean-room patch apply (01–04)** | `git apply --check` + `git apply` on fresh copy of `/var/tmp/antigravity-overnight-20261207/source` | **PASS** (4/4 patches clean) |
| **PowerPC WUT C syntax & warnings** | `powerpc-eabi-gcc -fsyntax-only -Wall -Wextra -Werror` on `vpad_bridge.c` and `loading_host.c` against real WUT headers | **PASS** (0 warnings, 0 errors) |
| **PowerPC Cafe Rust cross-compile check** | `cargo +nightly check --offline --release --lib --target powerpc-nintendo-cafe --features gx2-hud-view-lanes,gx2-screen-overlays,gx2-clear-fog` | **PASS** (`CAFE_PPC_RUST_CHECK_OK` across `horizon-wiiu-platform`, `horizon-client-render`, `horizon-client`, `horizon-wiiu-loading-host`, `horizon-wiiu-loading-app`) |
| **Host C KPAD bridge & rumble isolation** | `gcc -Wall -Wextra -Werror` on `wiiu/diagnostics/kpad-bridge-test/host_test.c` | **PASS** (`36/36 kpad_bridge host checks passed`) |
| **Host Rust `horizon-wiiu-platform`** | `cargo test --offline --manifest-path wiiu/platform/Cargo.toml` | **PASS** (`32 passed; 0 failed`) |
| **Host Rust `horizon-client-render` check** | `cargo check --offline -p horizon-client-render --lib` | **PASS** (`HORIZON_CLIENT_RENDER_CHECK_OK`) |
| **Host Rust 1–5 player integration suite** | `rustc --edition 2021 --test -D warnings` on `wiiu_multiplayer.rs` + `multi_view.rs` + `wiiu/diagnostics/multiplayer-integration-test/host_test.rs` | **PASS** (`11 passed; 0 failed`) |
| **Public tree check** | `python3 tools/check_public_tree.py` | **PASS** |

## 6. Cemu 2.6 Multi-Controller Test Plan

Use Cemu 2.6 Vulkan with TV (`1920x1080`) + GamePad separate window (`854x480`) and 5 configured controller profiles in `<cemu>/controllerProfiles/`:
- `controller0.xml`: **Wii U GamePad** (`VPAD_CHAN_0`) — Player 1
- `controller1.xml`: **Wii U Pro Controller** (`KPAD ch 0`) — Player 2
- `controller2.xml`: **Wii U Classic Controller** (`KPAD ch 1`) — Player 3
- `controller3.xml`: **Wiimote + Nunchuk** (`KPAD ch 2`) — Player 4
- `controller4.xml`: **Wii U Pro Controller** (`KPAD ch 3`) — Player 5

### Qualification Matrix

| Test ID | Scenario | Expected Verification Criteria |
|---|---|---|
| **MP-01** | **Default-off single-player regression** (`localMultiplayer:false`, no marker/env) | Pressing A/`+` on `controller1..4` does NOT raise join offers; `present_frame` takes stock Phase 4 single-player path; zero extra MEM1/MEM2 usage; frame cadence matches baseline. |
| **MP-02** | **2-player GamePad + TV** (`local-multiplayer.enable`, `gamepad_on_tv=false`) | Press A twice on `controller1` (Pro Controller) while P1 is in-world -> P2 joins as `P2` full-screen on TV (`1920x1080`), P1 plays independently on GamePad (`854x480`). Move/look/mine/place independently; verify P1 cannot be reassigned to KPAD. |
| **MP-03** | **2-player GamePad-on-TV (H & V split)** (`gamepad_on_tv=true`) | Toggle `splitscreenTwo` between `1` (side-by-side `960x1080`) and `2` (top/bottom `1920x540`); verify P1 renders on both DRC and TV slot 0, P2 on TV slot 1, aspect ratio & HUD scale readable with zero seam bleed. |
| **MP-04** | **3-player & 4-player TV layouts** | Join `controller2` (Classic) and `controller3` (Wiimote+Nunchuk). Verify 3-way TV layouts (`splitscreenThree` 0/1/2) and 4-way quadrant layout with `gamepad_on_tv=true`. |
| **MP-05** | **5-player full session (4 TV quadrants + GamePad)** | Join `controller4` (Pro Controller). Verify `gamepad_on_tv` automatically becomes unavailable/disabled, TV renders 4 exact `960x540` quadrants (P2–P5) with zero overlap/gaps, DRC renders P1 (`854x480`), all 5 cameras/inventories/HUDs move independently. |
| **MP-06** | **Controller disconnect, reconnect & leave** | Disconnect `controller2` mid-game -> P3 seat enters `Disconnected`, its rumble stops immediately, other 4 players continue uninterrupted. Reconnect `controller2` -> P3 reclaims its seat cleanly with neutral-rearm protection. Use Pause -> Disconnect on P4 -> TV reflows cleanly from 4 quadrants to 3-way split. |
| **MP-07** | **Per-player F3 & `swkbd`/OSK coordination** | Toggle F3 on P2 -> F3 appears ONLY in P2's TV viewport (not P1/P3/P4/P5). Open a sign/chat textbox on P1 (acquires `swkbd`), simultaneously open chat on P2 -> P2 cleanly falls back to Horizon native OSK inside P2's viewport; committing P1's `swkbd` delivers text ONLY to P1. |
| **MP-08** | **Save & reload persistence** | Have all players move to distinct coordinates and hold distinct items; P1 triggers Save & Quit -> all guests disconnect cleanly before durable save barrier; reopen world and rejoin P2–P5 -> each profile restores its own inventory, position, and `options.txt`. |

### Remaining Physical Wii U Console Verification
- Real Bluetooth pairing & hotplug of physical Wii U Pro Controllers, Classic Controllers, and Wii Remote + Nunchuk alongside the GamePad (`VPAD_CHAN_0`).
- Physical `VPADControlMotor` + `WPADControlMotor` per-slot rumble verification (confirming P1 damage rumbles only the GamePad and P2 damage rumbles only KPAD ch 0).
- Physical `nn::swkbd` GamePad ownership + concurrent Horizon OSK fallback on TV viewports.
- Sustained physical FPS & MEM1/MEM2 high-water profiling at 2, 3, 4, and 5 players against the targets in `docs/gx2/independent-views.md` (2p >= 30 FPS, 4p/5p >= 20 FPS).
