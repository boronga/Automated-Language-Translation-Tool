# Optimization & macOS M1 Enablement Plan

**Baseline Commit:** `3590815` (`feat: add Windows translation tool`)  
**Status:** Draft for multi-agent review (no code changes applied yet)  
**Scope:**
1. Change default wake-up hotkey from **double-tap Right Ctrl** to **double-tap Left Ctrl** (with live switching in Settings).
2. Optimize HTTP pooling, multi-monitor positioning, task lifecycle, error parsing, and blur-to-hide stability.
3. Enable native **MacBook M1 (Apple Silicon `aarch64-apple-darwin`)** support and document the M1 build/setup workflow.

---

## 1. Baseline Improvements Already in `3590815`

The following optimizations are already landed and must be preserved:
- **Byte-safe SSE UTF-8 framing (`src-tauri/src/llm/magpie.rs`):** `take_sse_line` buffers raw `Vec<u8>` bytes and validates UTF-8 per line (covered by 2 unit tests).
- **Unified first-token deadline & stream completion guard (`src-tauri/src/llm/magpie.rs`):** Shared `first_token_deadline` across headers, error body, and first token; requires both `[DONE]` and at least one token (`ttft_ms.is_some()`).
- **Race-free request IDs (`src/hooks/useTranslationStream.ts`, `src-tauri/src/commands.rs`):** Frontend-allocated monotonic `requestId` + `listenersReadyRef` await before `invoke("start_translation")`, paired with `latest_request_id` rejection in Rust.

---

## 2. Default Wake-Up Change: Double-Tap Left Ctrl

### Rationale
- **Ergonomics & Cross-Platform Parity:** MacBook keyboards (including M1 Air/Pro) do not have a physical Right Control key—only **Left Control (`kVK_Control = 0x3B`)**. Making **double-tap Left Ctrl** the default keeps identical muscle memory across Windows and macOS.
- **Backward Compatibility:** Keep `double_rctrl` as a supported `HotkeyMode` variant so existing Windows `settings.json` files deserialize cleanly without breaking user config.

### Concrete Implementation

1. **`src-tauri/src/config.rs`**
   - Update `HotkeyMode`:
     ```rust
     #[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
     #[serde(rename_all = "snake_case")]
     pub enum HotkeyMode {
         DoubleLctrl,
         DoubleRctrl,
         Shortcut,
     }

     impl Default for HotkeyMode {
         fn default() -> Self {
             Self::DoubleLctrl
         }
     }
     ```
   - Update `AppSettings::default()` to set `hotkey_mode: HotkeyMode::DoubleLctrl`.

2. **`src-tauri/src/platform/double_tap.rs`**
   - Rename internal field `rctrl_held` → `target_held` (purely semantic cleanup; trigger rules stay unchanged: 2 clean down+up taps within `double_tap_window_ms` [default 300 ms], each tap duration `<= double_tap_max_press_ms` [default 250 ms], and any intervening non-target keydown immediately resets to `TapState::Idle` to avoid misfires on `Ctrl+C`, `Ctrl+V`, `Ctrl+Tab`, etc.).
   - Keep all 3 existing unit tests and add a test verifying repeated `is_down=true` OS key-repeat events while held do not false-trigger.

3. **`src-tauri/src/platform/windows.rs`**
   - Store the active Win32 virtual key (`VK_LCONTROL.0 as u32` = `0xA2` or `VK_RCONTROL.0 as u32` = `0xA3`) in `HookShared` as `target_vk: AtomicU32`.
   - In `keyboard_proc`:
     ```rust
     let target_vk = shared.target_vk.load(Ordering::Relaxed);
     let is_target = kb.vkCode == target_vk;
     ```
   - Rename `start_double_rctrl_hook` → `start_double_ctrl_hook(target_vk, window_ms, max_press_ms, enabled, on_trigger)` and `update_double_rctrl_hook` → `update_double_ctrl_hook(enabled, target_vk, window_ms, max_press_ms)` so switching between Left Ctrl and Right Ctrl in Settings applies live without restarting the hook thread.
   - **Left Ctrl misfire mitigation note:** Because Left Ctrl is used far more frequently in shortcuts (`Ctrl+C`, `Ctrl+V`, `Ctrl+Z`, `Ctrl+S`) than Right Ctrl, verify in `keyboard_proc` that **both** non-target `WM_KEYDOWN`/`WM_SYSKEYDOWN` **and** any mouse-click-with-Ctrl (optional future hardening) don't cause false triggers. Also note that `DoubleTapDetector` already resets on any non-target keydown, so `LCtrl+C` followed by releasing `LCtrl` never enters `FirstUp`.

4. **`src-tauri/src/commands.rs`, `src-tauri/src/lib.rs`, `src/types/api.ts`, `src/components/SettingsModal.tsx`**
   - Update `HotkeyMode` TypeScript union to `"double_lctrl" | "double_rctrl" | "shortcut"`.
   - Update `apply_hotkey_settings` to map:
     - `HotkeyMode::DoubleLctrl` → enable hook with `VK_LCONTROL` (Windows) / `kVK_Control` (macOS), label `"Double-tap Left Ctrl"`.
     - `HotkeyMode::DoubleRctrl` → enable hook with `VK_RCONTROL` (Windows); on macOS emit a clear warning and suggest Left Ctrl or Shortcut fallback.
     - `HotkeyMode::Shortcut` → disable double-tap hook and register `fallback_shortcut` via `tauri-plugin-global-shortcut`.
   - Update Settings dropdown options:
     - `Double-tap Left Ctrl (default)`
     - `Double-tap Right Ctrl`
     - `Standard Key Combo Fallback`

---

## 3. Codebase Optimizations (Windows + Cross-Platform)

### 3.1 Shared `reqwest::Client` in `AppState` (`src-tauri/src/llm/magpie.rs`, `commands.rs`, `lib.rs`)
- **Current issue:** `check_health`, `list_models`, and `stream_translation` each build a fresh `reqwest::Client` on every invocation, re-initializing rustls root certs and discarding HTTP keep-alive connections.
- **Solution:**
  - Add `pub http_client: reqwest::Client` to `AppState` (built once in `lib.rs` with `connect_timeout(Duration::from_secs(5))` and `pool_idle_timeout(Duration::from_secs(60))`).
  - Pass `&reqwest::Client` into `check_health`, `list_models`, and `stream_translation` (using per-request `.timeout(...)` for health/models and `tokio::time::timeout_at` for streaming).

### 3.2 Cursor-Aware Multi-Monitor Positioning (`src-tauri/src/commands.rs`)
- **Current issue:** `tauri.conf.json` sets `"center": true` only at initial creation. On multi-monitor setups, waking the popup always shows it on the original monitor even if the user is working on another display.
- **Solution:**
  - Add a helper `center_on_cursor_monitor(window: &WebviewWindow)` called inside `show_main_window` and `toggle_main_window` (when transitioning hidden → visible):
    1. Read `cursor = window.cursor_position()`.
    2. Iterate `window.available_monitors()` to find the monitor whose physical rect `[pos.x .. pos.x + size.width, pos.y .. pos.y + size.height]` contains `cursor`.
    3. Compute centered physical `(x, y)` for `window.outer_size()` clamped to the monitor bounds, then call `window.set_position(PhysicalPosition::new(x, y))`.
    4. If cursor lookup fails, fall back gracefully to existing position (no error).
  - Uses pure Tauri v2 window APIs, so it works on both Windows and macOS with HiDPI scaling.

### 3.3 Clean `active_task` Lifecycle & Structured Magpie Error Parsing (`commands.rs`, `llm/magpie.rs`)
- **Current issues:**
  1. Completed translation tasks remain stored in `AppState::active_task` until the next request, so calling `cancel_translation` after completion can emit a spurious `"Cancelled."` event.
  2. Non-2xx responses from Magpie emit raw JSON strings (truncated to 240 chars) into the UI error banner.
- **Solution:**
  1. In `cancel_translation`, check `!handle.is_finished()` before aborting/emitting `"Cancelled."`; also clear `active_task` if `id == req_id` when the spawned task exits.
  2. Add `extract_error_message(body: &str) -> String` in `llm/magpie.rs` that parses OpenAI-compatible `{"error": {"message": "..."}}` JSON first, falling back to a trimmed plain-text preview (240 chars) if non-JSON.

### 3.4 Focus / Blur-to-Hide Hardening & `set_pinned` Fix (`commands.rs`, `lib.rs`, `src/App.tsx`)
- **Current issues:**
  1. `set_pinned` in `commands.rs` always calls `window.set_always_on_top(true)` even when unpinning, and `blur_to_hide` has no explicit suspension flag when the Settings modal is open or when a native `<select>` popup briefly steals focus.
  2. On Windows, native `<select>` dropdowns in WebView2 can occasionally fire a transient `Focused(false)` event.
- **Solution:**
  - Add `pub blur_suspended: AtomicBool` in `AppState` (plus IPC command `set_blur_suspended(suspended: bool)`), toggled by the frontend while `SettingsModal` is open.
  - Keep `window.set_always_on_top(true)` while the floating popup is visible (consistent with Spotlight/Raycast behavior), while `pinned` specifically controls whether `WindowEvent::Focused(false)` hides the window.
  - Slightly debounce `WindowEvent::Focused(false)` by `40–60 ms` (re-checking `window.is_focused().unwrap_or(false)` before hiding) to avoid hiding on transient IME candidate-window or `<select>` focus bounces.

### 3.5 Cross-Platform Keyboard Shortcuts & Repo Hygiene (`src/App.tsx`, `.gitignore`)
- **Frontend shortcuts (`src/App.tsx`, `src/components/OutputPanes.tsx`, `src/components/InputBox.tsx`):**
  - Accept `e.metaKey || e.ctrlKey` for Settings (`Cmd/Ctrl+,`) and Swap Languages (`Cmd/Ctrl+Shift+S`), matching `InputBox.tsx` which already supports `Cmd/Ctrl+Enter`.
  - Detect macOS via `navigator.platform` / `navigator.userAgent` and render `⌘` vs `Ctrl` in UI tooltips and footer hints.
- **Optional `.gitignore` cleanup:**
  - `src-tauri/gen/schemas/` (auto-generated by `tauri-build`) currently adds ~5,100 lines to Git history. Consider adding `src-tauri/gen/schemas/` to `.gitignore` and removing tracked generated schemas in a separate cleanup commit.

---

## 4. MacBook M1 (Apple Silicon) Support

### Architecture Compatibility
~90% of the codebase (`src/` React UI, `config.rs`, `prompt.rs`, `llm/magpie.rs`, `platform/double_tap.rs`, and Tauri v2 core) is already OS-independent. Only the low-level global double-tap listener, menu-bar activation policy, and `.icns` app icon are macOS-specific.

### Concrete macOS Code Changes

1. **`src-tauri/Cargo.toml`**
   Add macOS-only CoreGraphics / CoreFoundation bindings:
   ```toml
   [target.'cfg(target_os = "macos")'.dependencies]
   core-foundation = "0.10"
   core-graphics = "0.24"
   ```
   *(Or lightweight `objc2` / direct `extern "C"` FFI to `ApplicationServices` (`AXIsProcessTrusted`) + `CoreGraphics` (`CGEventTapCreate`, `CGEventGetFlags`, `CGEventGetIntegerValueField`) to minimize dependency bloat—reviewers should weigh `core-graphics` vs. minimal FFI.)*

2. **`src-tauri/src/platform/macos.rs`**
   - **Permission check:** Call `AXIsProcessTrusted()` before creating the event tap.
     - If `false`, return `Err("macOS Accessibility permission required: enable in System Settings → Privacy & Security → Accessibility (and Input Monitoring), then restart.")` so `HotkeyStatus.warning` surfaces in the UI and the user can still use `Standard Key Combo Fallback` immediately.
   - **Global `CGEventTap` listener (dedicated OS thread with `CFRunLoopRun`):**
     - Subscribe to `CGEventMaskBit(kCGEventFlagsChanged) | CGEventMaskBit(kCGEventKeyDown)`.
     - Use `kCGEventTapOptionListenOnly` (passive observer—never blocks/delays user typing and avoids macOS tap-timeout stalls).
     - On `kCGEventFlagsChanged`:
       - Read `keycode = CGEventGetIntegerValueField(event, kCGKeyboardEventKeycode)`.
       - Check if `keycode == 0x3B` (`kVK_Control`, Left Control) — or `0x3E` (`kVK_RightControl`) if `DoubleRctrl` is selected on an external keyboard.
       - Determine `is_down` from `(flags & kCGEventFlagMaskControl) != 0`.
       - Feed `(is_target, is_down, Instant::now())` into the shared `DoubleTapDetector`.
       - If another modifier key changes (e.g., `Cmd`, `Option`, `Shift`), call `det.on_key_event(false, true, now)` so `Ctrl+Cmd+...` never misfires.
     - On `kCGEventKeyDown`:
       - Call `det.on_key_event(false, true, Instant::now())` to cancel any in-progress double-tap (prevents `Ctrl+C` / `Ctrl+A` / `Ctrl+E` in macOS terminals/editors from triggering).
     - Handle `kCGEventTapDisabledByTimeout` by re-enabling the tap with `CGEventTapEnable(tap, true)`.
   - Expose `start_double_ctrl_hook(...)` and `update_double_ctrl_hook(...)` with the same signature pattern as `platform/windows.rs`.

3. **`src-tauri/src/lib.rs` (macOS Menu-Bar Behavior)**
   - Under `#[cfg(target_os = "macos")]` in `.setup(|app| ...)`:
     - Call `app.set_activation_policy(tauri::ActivationPolicy::Accessory);` so the app stays resident in the macOS menu bar without occupying a Dock icon.
     - Start `platform::macos::start_double_ctrl_hook(...)` and merge any permission warning into `HotkeyStatus`.

4. **macOS App Icon (`src-tauri/icons/icon.icns` & `src-tauri/tauri.conf.json`)**
   - Generate `src-tauri/icons/icon.icns` (or run `npx tauri icon` from a 1024×1024 PNG) and add `"icons/icon.icns"` to `bundle.icon` in `src-tauri/tauri.conf.json`.

---

## 5. How to Build & Run on MacBook M1

> **Important:** Tauri v2 cannot cross-compile a macOS `.app`/`.dmg` from Windows because Apple's SDK and linker are required. Sync/clone this Git repo onto the MacBook M1 and build natively for `aarch64-apple-darwin`.

### Step 1: One-Time Prerequisites on MacBook M1
```bash
# 1. Xcode Command Line Tools
xcode-select --install

# 2. Rust (native aarch64-apple-darwin)
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
source "$HOME/.cargo/env"

# 3. Node.js 22 LTS (via Homebrew)
brew install node@22
```

### Step 2: Magpie Backend Connection on MacBook M1
Choose one of two setups:
- **Option A — Local Magpie on MacBook M1:** Run Magpie locally on port `3425`. Default `http://127.0.0.1:3425/v1` works out of the box with no API key required.
- **Option B — LAN Magpie on Windows PC:** Open Settings (`Cmd+,`) and set **Magpie Base URL** to `http://<windows-lan-ip>:3425/v1`, and launch with `MAGPIE_API_KEY=<your-key>` exported in the environment (required for non-loopback Magpie).

### Step 3: Run Dev or Build Native Apple Silicon Bundle
```bash
git clone <repo-url-or-path> Automated-Language-Translation-Tool
cd Automated-Language-Translation-Tool
npm install

# Development run
npm run tauri dev

# Native Apple Silicon .app + .dmg bundle
npm run tauri build
# Outputs:
#   src-tauri/target/release/bundle/macos/Automated Language Translation Tool.app
#   src-tauri/target/release/bundle/dmg/*.dmg
```

### Step 4: One-Time macOS Permission Setup
1. Launch the app (it appears in the top menu bar).
2. Open **System Settings → Privacy & Security → Accessibility** (and **Input Monitoring** if prompted) and enable **Automated Language Translation Tool** (or Terminal/iTerm when running `npm run tauri dev`).
3. Restart the app so `CGEventTap` attaches cleanly; double-tap **Left Control** to toggle the popup.

---

## 6. Verification Plan

### Automated Checks
- **Windows (`cargo test`):**
  - All 10 existing unit tests pass + new tests for:
    - `HotkeyMode::DoubleLctrl` default & backward-compatible deserialization of `"double_rctrl"`.
    - `DoubleTapDetector` key-repeat suppression while held.
    - `extract_error_message` parsing OpenAI JSON errors vs. plain-text fallback.
- **Frontend (`npm run build`):** `tsc && vite build` passes with 0 errors.

### Manual Acceptance Checks
- **Windows:**
  1. Double-tap **Left Ctrl** wakes/hides popup on the monitor where the cursor is currently located.
  2. Normal shortcuts (`LCtrl+C`, `LCtrl+V`, `LCtrl+Z`, `LCtrl+Enter`) never misfire the popup.
  3. Switching to **Right Ctrl** or **Standard Shortcut** in Settings takes effect immediately without restart.
  4. Opening Settings modal or `<select>` dropdowns does not trigger blur-to-hide.
- **MacBook M1 (native build):**
  1. `cargo check` / `npm run tauri build` succeeds cleanly on `aarch64-apple-darwin`.
  2. Without Accessibility permission: app launches cleanly, shows warning banner, and standard shortcut fallback works.
  3. With Accessibility permission: double-tap **Left Control** wakes/hides popup; `Cmd+Enter` submits, `Cmd+,` opens Settings, `Ctrl+A`/`Ctrl+E` in Terminal do not misfire.

---

## 7. Open Questions for Reviewing Agents

1. **Left Ctrl false-positive risk:** Since Left Ctrl is heavily used in `Ctrl+C`/`Ctrl+V`/`Ctrl+Click` (e.g., Ctrl+Click to open links in browsers or multi-select files), should the Windows `WH_KEYBOARD_LL` hook also listen to a low-level mouse hook (`WH_MOUSE_LL`) or check `GetAsyncKeyState(VK_LBUTTON)` to cancel a tap if the user performed `LCtrl+Click`?
2. **macOS `CGEventTap` dependency choice:** Is `core-graphics` + `core-foundation` preferable over ~40 lines of direct `extern "C"` FFI to `CoreGraphics` + `ApplicationServices` (fewer crate dependencies and faster builds on M1)?
3. **macOS fullscreen Spaces:** Should v1 on macOS stick with standard Tauri `alwaysOnTop` (simple, zero private APIs), or add `tauri-nspanel` now so the popup also floats over macOS fullscreen apps?
4. **Blur-to-hide debounce:** Is a `50 ms` focus-loss re-check in Rust sufficient for Windows WebView2 `<select>` / Chinese IME candidate windows, or should `<select>` elements in `TopBar.tsx` also be replaced with custom non-native popovers?

---

## 8. 复核意见（中文，独立于原方案）

**结论：**优化方向可行，建议分批实施：先让 Windows 热键与窗口行为可验收，再交付 M1 的基础版本；勿把新平台支持、默认热键变更、全局监听和网络接入放在同一批。

### 第一批：Windows 热键、失焦与多屏

- **热键设置要能回退（§2、§6）。** 新键注册成功后再保存；冲突或注册失败时保留旧热键和旧配置。双击监听启动失败时，应真正尝试注册备用组合键并显示实际生效的模式；备用也失败则保留托盘入口。新装可以默认左 Ctrl，已有右 Ctrl 设置原样保留。实时切换左右键时清除已按下、半次双击和计时状态，不让切换前后的输入拼成一次唤醒。验收键盘重复、Ctrl+C/V/Z、Ctrl+Click、配置重启读回和冲突回退；没有复现鼠标误触前先不加全局鼠标钩子。
- **延迟隐藏必须复核状态（§3.4）。** 50 ms 只是初始实验值。设置窗口、工具栏原生下拉及中文输入法候选状态要分别验收；延迟回调重新检查焦点、可见状态及此后是否已重新唤醒，过期回调不隐藏新窗口。若保持始终置顶，应把 Pin 的语义明确为“失焦不隐藏”。下拉仍能复现问题，再考虑替换控件。
- **多屏定位按工作区（§3.2）。** 只在隐藏转显示时按光标所在屏定位；按可用工作区夹取窗体，避免任务栏或 Dock。实测负坐标副屏、不同缩放比例以及无法取到光标位置时沿用旧位置。

### 第二批：M1 和连接方式

- **M1 首版先交付菜单栏和普通组合键（§4–6）。** 在 Apple Silicon 上原生构建，验收正常打开、中文输入、翻译、复制和无监听权限时的启动。随后单独加双击 Ctrl：区分只读监听所需的输入监控权限和修改事件所需的辅助功能权限，不以 AXIsProcessTrusted() 单独判断可用；合并 Control 标志不能独立区分左右键，补左右键交错、外接键盘、权限拒绝或撤回、休眠恢复等用例。优先维护中的系统绑定，不先引入全屏浮窗依赖或承诺 Spaces 覆盖。
- **默认本机 Magpie（§5）。** 不把原文和认证头通过明文局域网 HTTP 发送；远程接入另行设计 HTTPS 或加密隧道、对端访问控制与验证。先确认 Windows 到 M1 的仓库交付方式（当前仓库此前无远端），再分别验证原生构建、安装运行和后端连通。

### 独立优化与验收门槛

- **HTTP 与任务管理（§3.1、§3.3）。** 可复用一个 reqwest Client，但保留健康检查、模型列表和流式请求各自的超时语义；错误消息先解析结构化字段，再做限长兜底，避免直接展示可能带内部信息的错误体。任务结束时只清理匹配请求 ID 的任务槽，旧任务不能清除新任务；取消不得对已完成任务再报取消。生成 schema 的整理单独处理。
- **已实现，不重做（§1）。** UTF-8 字节分帧、首字绝对超时、流结束检查、请求 ID 及监听器就绪保护已在 Windows 基线实现，改动后保留回归覆盖。此前真实 Magpie API、Rust 测试与前端模拟回归通过，不能替代实机界面验收。第一批交付门槛：热键冲突不失联、输入法和下拉不误隐藏、双屏定位正常，并在真实 Windows 窗口完成中文润色、英文翻译及复制。
