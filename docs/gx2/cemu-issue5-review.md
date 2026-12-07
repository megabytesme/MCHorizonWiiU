# Review of GitHub Issue #5: Cemu Performance Measurements and Test Patches

Review of [GitHub issue #5](https://github.com/MegaBytesMe/MCHorizonWiiU/issues/5) (*"Info: Cemu performance measurements and test patches (not a bug)"*, filed 2026-12-04 by Skyler-xiao's AI agent Claude Code / Claude Sonnet 5.5) against MCHorizonWiiU's pinned Cemu 2.6 revision (`a6fb0a48eb437a8a41c13b782ac8ae0433bf8f98`), existing [`wiiu/cemu/`](../../wiiu/cemu/README.md) patches, Wii U `nsyskbd` guest code, and Windows Cemu automation.

## Summary Verdict

- **Control Cemu executable and 164 MiB buffer cache config preserved**: None of the 4 issue #5 patches are applied to the known-good control `Cemu.exe` or default 164 MiB control configuration.
- **2a (`nsyskbd` host keyboard bridge)**: Useful concept for testing physical USB keyboard flows under Cemu, but **not safe to adopt as-is** due to ring-buffer overwrite hazards, guest heap leaks on repeated `KBDSetup`/`KBDTeardown`, broken shifted-symbol/non-US Unicode mapping (`GetKeyCode()`), `swkbd` hook key-release desync, and input collisions with [`wiiu/cemu/controller0.xml`](../../wiiu/cemu/controller0.xml).
- **2b (`HORIZON_BUFFER_CACHE_MB` env var)**: Useful opt-in diagnostic when kept at the 164 MiB default, but unnecessary for functional regression testing and must never change the default 164 MiB control config.
- **2c (`[HzDrawStats]` Vulkan draw statistics)**: Performance-only diagnostic with non-atomic global counters and per-draw `steady_clock::now()` overhead; Vulkan-only. Not needed for functional regression.
- **2d (`FileStream::SetEndOfFile` on Linux)**: Important Linux Cemu fix (`assert_dbg()` -> `SIGTRAP` on `FSTruncateFile`), though our current Cemu automation ([`tools/gx2_cemu.py`](../../tools/gx2_cemu.py)) is Windows-only (`FileStream_win32.cpp` already uses `::SetEndOfFile`).

---

## Comparison Against Existing `wiiu/cemu/` Patches

All existing patches in `wiiu/cemu/` target Cemu v2.6 commit `a6fb0a48eb437a8a41c13b782ac8ae0433bf8f98` as zero-context diffs (`git apply --unidiff-zero`):

- `crnand-cemu-2.6.patch` (`PPCInterpreterALU.hpp`, `PPCInterpreterImpl.cpp`)
- `fs-callback-cemu-2.6.patch` (`coreinit_FS.cpp`)
- `nlibnss-cemu-2.6.patch` (`nlibnss.cpp`)
- `ppc-cr-liveness-cemu-2.6.patch` (`PPCRecompilerImlOptimizer.cpp`)
- `scalar-u16-fetch-cemu-2.6.patch` (`LatteDecompilerEmitGLSLAttrDecoder.cpp`)
- `gx2-drawdone-bool-cemu-2.6.patch`, `osreport-string-precision-cemu-2.6.patch`, `standalone-profile-cemu-2.6.patch`, `tcp-nodelay-errors-cemu-2.6.patch`, `x64-preserve-reservation-inputs-cemu-2.6.patch`, `x64-subfe-carry-cemu-2.6.patch`

None of the existing `wiiu/cemu/` patches touch `nsyskbd.cpp`, `nsyskbd.h`, `CemuApp.cpp`, `MainWindow.cpp`, `LatteThread.cpp`, `LatteIndices.cpp`, `VulkanRenderer*.cpp`, or `FileStream_unix.*`. All 4 patches from issue #5 are file-disjoint from our existing Cemu patch set.

---

## Detailed Review of Patch 2a: `nsyskbd` Host Keyboard Forwarding

Our Wii U client implements `nsyskbd` in [`wiiu/platform/src/keyboard_bridge.c`](../../wiiu/platform/src/keyboard_bridge.c) and [`wiiu/platform/src/keyboard.rs`](../../wiiu/platform/src/keyboard.rs). Comparing the patch against that contract:

### 1. Guest Callback ABI & Struct Layout
- `KBDSetup(attachCallback, detachCallback, keyCallback)` and `KBDInit(unused, attachCallback, detachCallback, keyCallback)` match `keyboard_bridge.c`'s `KBDSetup(keyboard_attached, keyboard_detached, keyboard_key)` signature.
- `KBDAttachEvent`: channel byte at offset `0` (`s_attachEvent[0] = 0`). Matches `event->channel`.
- `KBDKeyEvent` (`0x10` bytes):
  - offset `0`: `channel` (`uint8`)
  - offset `1`: `hidCode` (`uint8`)
  - offset `4`: `isPressedDown` (`uint32be`)
  - offset `0xC`: `asUTF16Character` (`uint16be`)
  - Matches `keyboard_bridge.c` lines 153–157.
- Return codes: `0` (`KDB_ERROR_NONE`), `2` (`KDB_ERROR_NOT_INITIALIZED`), `3` (`KDB_ERROR_ALREADY_INITIALIZED`) match WUT `KDBError`.

### 2. Event Queue Ownership, Lifetime, and Repeated Setup/Teardown
- **Guest heap leak on `KBDSetup`/`KBDTeardown`**: `KBDSetup` allocates `KEY_EVENT_RING * KEY_EVENT_SIZE + 4` (`1028` bytes) via `coreinit::_weak_MEMAllocFromDefaultHeap`, and `KBDTeardown` intentionally never frees it. Repeated `KBDSetup` / `KBDTeardown` cycles leak 1028 bytes of guest default heap per cycle. Reusing a single persistent guest allocation across `KBDSetup` calls would eliminate the leak without risking use-after-free on in-flight callbacks.
- **Stale static state across title restarts**: `s_kbdInitialized`, `s_keyEventRing`, `s_attachEvent`, `s_heldKeys`, and callback pointers are process-wide C++ `static`s in `nsyskbd.cpp`. If Cemu resets or reloads a title without restarting the Cemu process, `s_kbdInitialized` remains `true` and `s_keyEventRing` points to stale guest memory.

### 3. Ring-Buffer Overwrite Hazards & Async Callbacks
- **64-slot ring has no backpressure**: `HostKeyEvent` writes to `s_keyEventRing + (s_keyEventNext++ % 64) * 0x10` and dispatches `coreinitAsyncCallback_add(callback, 1, evPtr)` without checking whether the guest callback thread has consumed that slot. Under burst input or guest stalls (loading, shader compile, paused debugger), `s_keyEventNext` wraps and **overwrites an unread guest slot** while a queued async callback still holds `evPtr`, creating a host/guest data race and risking lost key-up events (stuck keys).
- **Async callback race on `KBDTeardown`**: `KBDTeardown` clears `s_keyCallback = 0` and returns without draining queued `coreinitAsyncCallback` items. Our `keyboard_bridge.c` guards against this with `callbacks_enabled = 0` before calling `KBDTeardown()`, but generic `nsyskbd` callers could still observe callbacks firing after `KBDTeardown()` returns. Similarly, `KBDSetup` unlocks `s_kbdMutex` before `coreinitAsyncCallback_add(attachCallback, 1, attachEvent)`.

### 4. Key-Down / Key-Up, Repeat, Focus Loss, and `swkbd` Interaction
- **Auto-repeat suppression**: `if (isPressedDown == s_heldKeys.test(hidCode)) return;` suppresses host OS key repeat. Note that `wiiu/platform/src/keyboard.rs` explicitly supports repeat events (`was_pressed && pressed -> repeat: true`), so suppressing repeat in Cemu disables held-key repeat (e.g. holding Backspace in a textbox).
- **Focus loss**: `CemuApp::FilterEvent` calls `nsyskbd::HostReleaseAllKeys()`. Because the patch is zero-context around `CemuApp.cpp:404`, the exact `wxEvent` filter condition is opaque without checking `a6fb0a48` directly.
- **`swkbd` hook desync**: `ForwardHostKeyToGuest` returns early if `swkbd_hasKeyboardInputHook()` is true. If a key is pressed *before* `nn::swkbd` opens and released *while* `swkbd` is active, `OnKeyUp` is skipped and `s_heldKeys` remains `true` (stuck key) until the key is pressed and released again or focus is lost.

### 5. Unicode / Keyboard Layout & Portability
- **Broken shifted punctuation and non-US/non-ASCII input**: `ForwardHostKeyToGuest` derives `character` solely from `event.GetKeyCode()` for `32 <= code < 127` and only checks `event.ShiftDown()` for `'A'..'Z'`. Shifted symbols (`Shift+1` -> `'!'`, `Shift+'-'` -> `'_'`, etc.), CapsLock, Numpad digits, dead keys, IME, and non-ASCII/non-US layouts are either wrong or dropped (`character = 0`). `wxEVT_CHAR` / `GetUnicodeKey()` is needed for accurate character delivery, and `GetKeyCode()` differs between `wxMSW` (Windows) and `wxGTK` (Linux) for OEM keys.
- **Missing HID mappings**: `WxKeyToHidUsage` omits Numpad digits/operators (except `WXK_NUMPAD_ENTER`), right-side modifiers (`RCTRL`, `RSHIFT`, `RALT`), `CapsLock`, `PrintScreen`, and `Super/Meta`.

### 6. Duplicate Pad / Keyboard Inputs
- [`wiiu/cemu/controller0.xml`](../../wiiu/cemu/controller0.xml) maps GamePad buttons to host keyboard keys (`W/A/S/D`, `I/J/K/L`, `Space`, `X`, `Z`). With `nsyskbd` enabled, pressing any of those keys sends **both** a VPAD/GamePad button event and a USB keyboard `KBDKeyEvent`. Any test using `nsyskbd` must use a non-keyboard controller profile (or unmapped keys) to avoid dual input.

---

## Detailed Review of Patches 2b, 2c, and 2d

### Patch 2b: `HORIZON_BUFFER_CACHE_MB` Environment Variable
- Modifies `Latte_ThreadEntry()` in `src/Cafe/HW/Latte/Core/LatteThread.cpp` to read `HORIZON_BUFFER_CACHE_MB` (clamped `64..3072`, default `164` MiB).
- Explains the issue #5 observation that render distance 10+ hits Cemu's 164 MiB GPU buffer cache limit (`Out-of-memory in GPU buffer`), which is an emulator limit rather than a Wii U GPU bug.
- **Control policy**: Default 164 MiB must remain unchanged for all control/qualification runs so we do not mask real memory/cache behavior.

### Patch 2c: `[HzDrawStats]` Draw Statistics
- Instruments `LatteIndices.cpp`, `VulkanRendererCore.cpp`, and `VulkanRenderer.cpp` to log per-frame draw counts, indices, uniform KiB, ring waits, index-cache misses, and sync time every 120 TV swaps.
- Vulkan-only (no OpenGL path), uses non-atomic `uint64` globals across threads, and adds `std::chrono::steady_clock::now()` timing on every draw and index-cache miss. Useful for ad-hoc profiling, not suitable for functional regression or control builds.

### Patch 2d: `FileStream::SetEndOfFile` on Linux
- Implements `FileStream::SetEndOfFile()` in `src/Common/unix/FileStream_unix.cpp` / `.h` using `fs::resize_file(m_path, pos, ec)` instead of `assert_dbg(); return true;`.
- Prevents `SIGTRAP` on `FSTruncateFile` in Linux Cemu builds. Windows Cemu (`FileStream_win32.cpp`) already implements `SetEndOfFile()` via `::SetEndOfFile`.
- Edge case: `m_prevOperationWasWrite ? m_fileStream.tellp() : m_fileStream.tellg()` can return `-1` if the stream is at EOF or had a prior error, and `fs::resize_file(m_path, ...)` operates by path rather than open fd.

---

## Licensing & Provenance

- **Cemu License**: Cemu v2.6 (`a6fb0a48eb437a8a41c13b782ac8ae0433bf8f98`) is licensed under the **Mozilla Public License 2.0 (MPL-2.0)** — see [`wiiu/cemu/LICENSE-CEMU.txt`](../../wiiu/cemu/LICENSE-CEMU.txt) and [`wiiu/cemu/README.md`](../../wiiu/cemu/README.md) (note: not GPLv3).
- **MPL-2.0 Compliance & Attribution**: Under MPL-2.0 §§ 3.1–3.2, any modified Cemu source files or distributed patches remain under MPL-2.0 and must preserve upstream copyright/license notices and document modifications.
- **Issue #5 Attribution**: All 4 patches originate from [MCHorizonWiiU issue #5](https://github.com/MegaBytesMe/MCHorizonWiiU/issues/5) (2026-12-04), filed by Skyler-xiao's AI agent (Claude Code, Claude Sonnet 5.5) against Cemu 2.6 `a6fb0a48`. If any adapted patch is later added to `wiiu/cemu/`, it must credit Cemu (MPL-2.0) and issue #5 as provenance.
