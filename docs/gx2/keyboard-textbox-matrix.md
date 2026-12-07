# Wii U Keyboard & Textbox Integration Matrix

This document inventories every reachable textbox across **Horizon Night** (`wiiu/pregame`, `wiiu/game-bridge/night_*.rs`) and **pinned upstream Horizon** (`crates/horizon-client`), along with keyboard backend selection, activation paths, and commit/cancel behaviour.

## Keyboard Backend Selection

- **Setting**: `controller.keyboard` in `horizon-controller.txt` (`TextKeyboard` in `crates/horizon-client-input/src/gamepad.rs`).
- **Wii U (`target_os = "cafe"`) options**:
  - `system` (**Wii U System**, default): Opens Nintendo Wii U `nn::swkbd` via `EventLoopCtl::open_text_input` -> `horizon_swkbd_request`. Migrates `"steam"` and `"auto"` to `system` on Cafe. Does **not** silently fall back to Horizon OSK if `swkbd` fails.
  - `horizon` (**Horizon**): Opens Horizon's built-in on-screen keyboard (`crates/horizon-client/src/osk.rs`).
  - `steam` is hidden in Wii U options (`TextKeyboard::AVAILABLE` on `target_os = "cafe"`).
- **Non-Wii U platforms**: Preserve `Auto`, `Horizon`, and `Steam` (`steam://open/keyboard` on Steam Deck).

## Activation & Delivery Paths

- **Controller Confirm (`Button::South` in focus/pointer mode)**: Calls `pad_open_keyboard(event_loop)` when `Kind::Field` is activated or on `sign_edit`.
- **GamePad Touch (`MouseInput::Left` Pressed on Cafe)**:
  - If Horizon OSK is open, `pad_osk_click` hit-tests the OSK panel/keys directly without yielding focus or clicking through.
  - Otherwise, after focusing a textbox (`pad_in_menu() && text_field_focused()`), `pad_open_keyboard(event_loop)` opens the configured keyboard.
- **Whole-field Commit (`swkbd` -> `Ime::Commit`)**: Replaces the focused field's text via `replace_focused_field_text` (instead of appending to `initial_text`).
- **Cancel / Foreground Loss**: `Ime::Disabled` clears `system_keyboard_pending`; `ProcUI` foreground loss closes `swkbd` cleanly and emits `Ime::Disabled`.

## Horizon Night Textboxes

| Area | Textbox | Source | Max Length | Notes / Status |
|---|---|---|---|---|
| Offline Profiles | New Offline Profile | `wiiu/game-bridge/night_menu.rs` (`Edit::NewProfile`) | 24 bytes | Opens `swkbd` via `Command::Keyboard` (`menu.input_limit`); `TEXT_ACCEPTED` trims & saves. |
| Offline Profiles | Rename Offline Profile | `wiiu/game-bridge/night_menu.rs` (`Edit::Profile`) | 24 bytes | Pre-fills current profile name; `TEXT_ACCEPTED` validates `store::label`. |
| Saved Servers | Add Server (Name) | `wiiu/game-bridge/night_menu.rs` (`Edit::NewServerName`) | 24 bytes | Transitions directly to `Edit::Address` on accept. |
| Saved Servers | Edit Server (Name) | `wiiu/game-bridge/night_menu.rs` (`Edit::ServerName`) | 24 bytes | Pre-fills server name; transitions to `Edit::Address`. |
| Saved Servers | Server Address / Port | `wiiu/game-bridge/night_menu.rs` (`Edit::Address`) | 128 bytes | Validates `host[:port]` (1–65535) via `store::endpoint`. |
| Microsoft Accounts | Vault PIN (Set / Unlock / Confirm) | `wiiu/game-bridge/night_online.rs` (`Page::Pin`) | 128 bytes | Uses `PRIVATE_INPUT` -> `horizon_swkbd_request_private` (masked password mode, no suggestions). |

## Upstream Horizon Textboxes

| Screen / Mode | Textbox | Source | Max Length | Backend Support |
|---|---|---|---|---|
| Title / Singleplayer | World Search | `crates/horizon-client/src/title.rs` (`Mode::Select`) | 50 | `focused_text_edit` + `Kind::Field` + `search_changed()` |
| Title / Singleplayer | Create World Name & Seed | `crates/horizon-client/src/title.rs` (`Mode::Create`) | 32 | `focused_text_edit` + `Kind::Field` |
| Title / Singleplayer | Edit / Rename World | `crates/horizon-client/src/title.rs` (`Mode::Edit`) | 32 | `focused_text_edit` + `Kind::Field` |
| Title / Singleplayer | Flat Preset Share / Buffet Search | `crates/horizon-client/src/title.rs` (`Mode::CreateFlat`, `Mode::CreateBuffet`) | 1230 / 50 | `focused_text_edit` + `Kind::Field` |
| Title / Multiplayer | Add / Edit Server (Name & Address/Port) | `crates/horizon-client/src/multiplayer.rs` (`Self::Edit`) | 128 | `focused_text_edit` + `Kind::Field` |
| Title / Multiplayer | Direct Connection | `crates/horizon-client/src/multiplayer.rs` (`Self::Direct`) | 128 | `focused_text_edit` + `Kind::Field` |
| Title / Multiplayer | Join Friend (Code & Relay) | `crates/horizon-client/src/multiplayer.rs` (`Self::Friend`) | 256 | `focused_text_edit` + `Kind::Field` |
| Title / Realms | Realm Invite / Join Code | `crates/horizon-client/src/realms.rs` (`SubScreen::JoinCode`) | 32 | `focused_text_edit` + `Kind::Field` |
| Title / Realms | Invite Player / Create Realm / Slot / Settings / Upload Search | `crates/horizon-client/src/realms.rs` | 32 | `focused_text_edit` + `Kind::Field` |
| In-Game | Chat & Commands | `crates/horizon-client/src/game/interface/chat.rs` (`Screen::Chat`) | 256 | `focused_text_edit` + `pad_auto_keyboard` + Tab/Up/Down suggestions |
| In-Game | Command Block | `crates/horizon-client/src/game/interface/command_blocks.rs` (`Screen::CommandBlock`) | 32500 | `focused_text_edit` + `Kind::Field` |
| In-Game | Sign Editor | `crates/horizon-client/src/game/interface/sign_edit.rs` | 384 (4 lines) | Multiline OSK (`New Line` + `Done`) / `swkbd` |
| In-Game | Book & Quill (Pages & Title) | `crates/horizon-client/src/game/interface/books.rs` | 1024 / 16 | Multiline OSK (`New Line` + `Done`) / `swkbd` |
| In-Game | Anvil Rename | `crates/horizon-client/src/game/interface/stations.rs` (`Screen::Inventory`) | 50 | `focused_text_edit` + `station_text` |
| In-Game | Creative Search & Recipe Book Search | `creative.rs` / `recipe_book.rs` | 50 | `focused_text_edit` + `Kind::Field` |
| In-Game | Social Screen Search | `crates/horizon-client/src/game/interface/social.rs` (`Screen::Social`) | 32 | `focused_text_edit` + `Kind::Field` |
| In-Game / Options | Settings Search, Language Search, Pack Search | `crates/horizon-client-render/src/options_ui.rs` (`Screen::Options`) | — | `ui.options.type_text` / `options_key` + `Kind::Field` |
| In-Game | World Options / Game Rules / Mod Settings | `world_options.rs` / `mods.rs` | — | `world_options_text` / `mod_browser_text` + `Kind::Field` |
| In-Game | Dialogs & Debug Options Search | `dialogs.rs` / `debug_options.rs` | — | `dialog_type` / `focused_text_edit` + `Kind::Field` |
| In-Game | Structure / Jigsaw / Test Block Editor | `block_editor.rs` (`Screen::BlockEditor`) | — | `block_editor_type` / `block_editor_key_code` + `Kind::Field` |
