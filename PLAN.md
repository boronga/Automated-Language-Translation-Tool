# Automated Language Translation Tool — Tauri v2 Implementation Plan

## 1. Goal & Scope

Build a lightweight, keyboard-first desktop utility in **Tauri v2 (Rust + TypeScript/React)** that runs resident in the system tray, wakes up via a customizable global shortcut from any application, polishes the user's input text (primarily Chinese), and translates it into the specified target language (primarily English).

- **Primary Target:** Windows 10/11 (native `.exe` / NSIS or `.msi` installer).
- **Cross-Platform Readiness:** Structured from day one so migrating to **macOS** later only requires implementing a small OS-specific Rust module (~85–90% shared codebase).
- **AI Backend:** Reuses the user's local **Magpie** gateway (`http://127.0.0.1:3425/v1`) for OpenAI-compatible streaming, model selection, and automatic quota failover.
- **Offline / Fallback Backend:** Automatically falls back to a free online translation endpoint when Magpie is stopped or unreachable (clearly labeled as translate-only without AI polishing).

---

## 2. Verified Local Environment & Prerequisites

Environment checks on this machine confirmed:
- **Local Magpie Gateway:** Running and reachable on Windows at `http://127.0.0.1:3425/api/hello` (`magpie v0.1.6651`).
- **Windows Host Toolchain:** Node.js `v26.15.0` and npm `11.18.0` are installed.
- **Missing Prerequisites (Phase 0):**
  - Install Rust (`rustup` with `x86_64-pc-windows-msvc` toolchain) on the **Windows host**.
  - Ensure **Microsoft Visual Studio C++ Build Tools** (Desktop development with C++) and **WebView2 Runtime** (preinstalled on Windows 11) are available on the Windows host.
  - Initialize Git (`git init`) before scaffolding so changes can be tracked cleanly.
- **Build Host Rule:** Tauri v2 development (`npm run tauri dev`) and release builds (`npm run tauri build`) must run natively on the **Windows host** (PowerShell / Windows Terminal), not inside WSL, because the app compiles against Win32 APIs (`windows-rs`) and WebView2.

---

## 3. System Architecture

```text
[Any Active Windows App]
        │
        ▼  (Global Hotkey, e.g. Alt+Space)
┌──────────────────────────────────────────────────────────────┐
│ Tauri v2 Rust Core (src-tauri)                               │
│  ├─ platform/windows.rs  ──► Capture prev HWND, safe paste   │
│  ├─ platform/macos.rs    ──► Future macOS CGEvent/NSPanel    │
│  ├─ llm/magpie.rs        ──► /api/hello, /v1/models, SSE     │
│  ├─ llm/fallback.rs      ──► Free web translation fallback   │
│  ├─ prompt.rs            ──► Polish + translate templates    │
│  └─ config.rs            ──► Persistent JSON preferences     │
└───────────────┬──────────────────────────────────────────────┘
                │ Tauri IPC Commands & Streaming Events
                ▼
┌──────────────────────────────────────────────────────────────┐
│ Frameless Floating UI (React + TypeScript + Tailwind)        │
│  ├─ Top Bar: Language Pair · Tone Preset · Engine Status     │
│  ├─ Input Pane: Multi-line Chinese/source text box           │
│  └─ Output Panes: [Polished Input] + [Translated Output]     │
└──────────────────────────────────────────────────────────────┘
```

### Planned Directory Layout

```text
Automated-Language-Translation-Tool/
├── PLAN.md
├── package.json
├── vite.config.ts
├── src/                          # Frontend (React + TypeScript + Tailwind)
│   ├── main.tsx
│   ├── App.tsx                   # Floating popup layout & keyboard navigation
│   ├── components/
│   │   ├── TopBar.tsx            # Lang selector, tone pills, Magpie status badge
│   │   ├── InputBox.tsx          # Auto-focused textarea with submit shortcuts
│   │   ├── OutputPanes.tsx       # Dual-pane live streaming (Polished + Translation)
│   │   └── SettingsModal.tsx     # Hotkey, Magpie model/port, auto-paste toggles
│   ├── hooks/
│   │   └── useTranslationStream.ts
│   └── types/
│       └── api.ts
└── src-tauri/                    # Native Rust Backend
    ├── Cargo.toml
    ├── tauri.conf.json
    └── src/
        ├── main.rs
        ├── lib.rs                # Tauri builder, tray setup, global shortcut registration
        ├── commands.rs           # IPC commands exposed to frontend
        ├── config.rs             # App config load/save (app_config_dir/settings.json)
        ├── prompt.rs             # System prompts, tone presets, delimited stream parser
        ├── llm/
        │   ├── mod.rs            # Unified Translator trait + orchestration
        │   ├── magpie.rs         # Magpie port detection, /api/hello, /v1/models, SSE stream
        │   └── fallback.rs       # Free online translation fallback provider
        └── platform/
            ├── mod.rs            # Cross-platform PlatformController trait
            ├── windows.rs        # Win32 HWND capture, clipboard retry, SendInput paste
            └── macos.rs          # Stub + trait impl notes for future macOS port
```

---

## 4. Key Technical Designs

### 4.1 Magpie Gateway Integration (`llm/magpie.rs`)
- **Port Discovery (Read-Only):** Read `%USERPROFILE%\.config\magpie\settings.json` (read-only; never write to it) to pick up a custom `port` if set, falling back to `127.0.0.1:3425`.
- **Health Check:** Call `GET http://127.0.0.1:<port>/api/hello` with a short timeout (~500 ms) on app launch and on demand.
- **Model Discovery:** Call `GET http://127.0.0.1:<port>/v1/models` with `Authorization: Bearer <gateway_key>` (defaulting to a named client token like `magpie-translator` or a user-configured gateway key so usage is tracked under its own app name in Magpie).
- **Streaming Request:** Call `POST http://127.0.0.1:<port>/v1/chat/completions` with `stream: true` using `reqwest` in Rust (avoiding WebView CORS issues and keeping network control in one place). Emit incremental token chunks to the frontend via Tauri Channel / Events and support instant cancellation (`AbortHandle`) if the user edits input or presses `Esc`.

### 4.2 Single-Pass Polish + Translate Prompting (`prompt.rs`)
To keep latency low (target 1–3 seconds total) while still letting the user verify how their Chinese was polished before translating, use a **single streaming LLM call** with lightweight section delimiters instead of JSON (which cannot be streamed cleanly into separate UI panes):

```text
[POLISHED]
<polished Chinese text>
[TRANSLATION]
<natural English translation>
```

- **Streaming Parser:** Rust parses incoming SSE chunks on the fly, routing tokens after `[POLISHED]` to the Polished pane and tokens after `[TRANSLATION]` to the Translation pane in real time.
- **Tone Presets:**
  - `Natural` (default): Idiomatic, clear everyday communication.
  - `Professional`: Polite, workplace-appropriate (emails, Slack, docs).
  - `Concise`: Short, direct, stripped of filler.
  - `Technical`: Preserves code identifiers, API names, and engineering terminology.
- **Direct Translate Mode (Optional Toggle):** Skips the `[POLISHED]` section for maximum speed when polishing isn't needed.

### 4.3 Free Online Translation Fallback (`llm/fallback.rs`)
- Triggered automatically (if enabled in settings) when Magpie is unreachable or returns a fatal error, or selectable manually in the TopBar.
- Uses a lightweight HTTP adapter (e.g., unofficial Google Translate web endpoint `translate.googleapis.com/translate_a/single` with MyMemory as secondary backup).
- Displays an explicit amber badge in the UI (`Free Fallback — Translate Only`) so the user knows no AI polishing occurred.

### 4.4 Global Hotkey & Safe Auto-Paste State Machine (`platform/windows.rs`)
Auto-paste is the highest-risk UX area on Windows. Implement it directly with `windows-rs` rather than high-level input crates:

1. **Capture Focus Before Showing Popup:** When the global shortcut fires (default `Alt+Space`), immediately record `prev_hwnd = GetForegroundWindow()` before showing/focusing the Tauri window.
2. **Window Positioning:** Show the frameless, always-on-top window centered on the monitor containing the cursor (respecting HiDPI scale factors), and focus the input textarea.
3. **Confirm & Copy:** When the user triggers *Paste Back*, optionally snapshot current clipboard text, then write the translated output to the Windows clipboard with a retry loop (up to 3 attempts, 20 ms backoff) to avoid `OpenClipboard` lock failures from Windows Clipboard History (`Win+V`) or other clipboard managers.
4. **Hide & Verify Focus Return:** Call `window.hide()`, then poll `GetForegroundWindow()` every 15 ms (up to 120 ms timeout) until it matches `prev_hwnd`. If focus did not return automatically, call `SetForegroundWindow(prev_hwnd)`.
5. **Release Stuck Modifiers:** Check `GetAsyncKeyState` for `Ctrl`, `Alt`, `Shift`, and `Win`, and send `KEYEVENTF_KEYUP` for any held modifier keys so synthetic paste doesn't become `Ctrl+Alt+V`.
6. **Dispatch Paste:** Send `Ctrl+V` via `SendInput`—or `Ctrl+Shift+V` when the target window class is a known terminal (e.g., `CASCADIA_HOSTING_WINDOW_CLASS` for Windows Terminal).
7. **Graceful UAC / Failure Fallback:** If the target window is elevated (UIPI blocks `SendInput`) or auto-paste is disabled, leave the translation on the clipboard and show a brief non-intrusive status confirmation.
8. **Optional Clipboard Restoration:** If enabled in settings, restore the user's previous clipboard content after ~300 ms.

### 4.5 Cross-Platform Isolation for Future macOS Support (`platform/macos.rs`)
Define a single Rust trait:
```rust
pub trait PlatformController: Send + Sync {
    fn capture_foreground_context(&self);
    fn paste_to_previous_app(&self, text: &str, preserve_clipboard: bool) -> Result<PasteOutcome, String>;
}
```
When porting to macOS later:
- Implement `PlatformController` using `NSApplication::hide()` + Quartz `CGEvent` (`Cmd+V`) + Accessibility permission check.
- Add `tauri-nspanel` so the popup floats over macOS fullscreen apps and Spaces.
- Keep all frontend code, Magpie client, prompt logic, fallback logic, and config unchanged.

---

## 5. UI & Keyboard Workflow

- **Default Window:** Frameless, rounded, subtle shadow, `640×420` (auto-grows up to screen limit), follows OS dark/light mode.
- **Keyboard-First Controls:**
  - `Alt+Space` (configurable): Toggle popup from any app.
  - `Enter` / `Ctrl+Enter`: Submit input for polish + translation (configurable: single-key `Enter` submits and `Shift+Enter` inserts newline, or vice versa).
  - `Ctrl+Enter` (after result ready) or click **Paste**: Hide popup and auto-paste translation into previous app.
  - `Ctrl+C` (when no text is selected): Copy translated output to clipboard.
  - `Tab`: Cycle tone preset (`Natural` → `Professional` → `Concise` → `Technical`).
  - `Esc`: Cancel active stream if running, or hide popup.
  - `Ctrl+,`: Open Settings modal.
- **System Tray Menu:** Open Translator, Settings, Refresh Magpie Models, Launch at Startup, Quit.

---

## 6. Phased Implementation Roadmap

| Phase | Scope & Deliverables | Est. Effort |
| :--- | :--- | :--- |
| **Phase 0: Environment & Scaffold** | Install Rust + MSVC Build Tools on Windows; `git init`; scaffold Tauri v2 + React + TypeScript + Tailwind; verify `npm run tauri dev` launches a blank frameless window on Windows. | **0.5 day** |
| **Phase 1: Core MVP** | System tray + `tauri-plugin-global-shortcut`; frameless popup UI; Magpie `/api/hello` + `/v1/models` + SSE streaming `/v1/chat/completions`; delimited dual-pane live streaming (`Polished` + `Translation`); manual copy button & `Esc` dismiss. | **1–1.5 days** |
| **Phase 2: Auto-Paste, UX & Fallback** | `platform/windows.rs` safe auto-paste state machine; clipboard backup/restore; tone presets & language selector; free online translation fallback; persistent Settings modal (`config.rs`); request cancellation on re-edit. | **1–1.5 days** |
| **Phase 3: Packaging & Polish** | `tauri-plugin-autostart` (launch with Windows); cursor-aware multi-monitor HiDPI positioning; edge-case hardening (Electron apps, Windows Terminal, elevated windows); NSIS/MSI release build; `platform/macos.rs` stub & porting notes. | **0.5–1 day** |

**Total Estimated Effort:** ~3.5–4.5 days for a polished daily-driver Windows build.

---

## 7. Verification & Testing Plan

### Automated Tests (`cargo test` & Frontend Unit Tests)
- Delimited stream parser tests (normal chunks, split delimiter across chunk boundaries like `[POLI` + `SHED]`, missing `[POLISHED]` header fallback, empty/cancelled stream).
- Config load/save round-trip and default fallback when config file is missing or malformed.
- Magpie `settings.json` port parsing (custom port, missing file fallback to `3425`).
- Fallback translation HTTP response parsing against recorded fixture payloads.

### Manual Windows Compatibility Matrix
Verify global hotkey wake-up, streaming latency, and auto-paste across:
1. **Browsers:** Chrome / Edge (web textareas, Gmail, GitHub).
2. **Electron / Chat Apps:** VS Code, Slack / Discord, WeChat.
3. **Native Windows Apps:** Notepad, Microsoft Word.
4. **Terminals:** Windows Terminal / PowerShell (`Ctrl+Shift+V` path).
5. **Elevated Admin Window:** Confirm graceful clipboard-only fallback without crashing or hanging.
6. **Magpie Offline Test:** Stop Magpie and verify automatic switch to Free Fallback with amber badge.

---

## 8. Open Decisions to Finalize During Review

Before starting Phase 0/1 implementation, confirm these 5 preferences:

1. **Enter Key Behavior:** Should `Enter` submit the prompt (with `Shift+Enter` for newline), or should `Ctrl+Enter` submit (keeping `Enter` for multi-line paragraphs)?
2. **Selected-Text Capture:** Do you want a second optional hotkey (e.g., `Alt+Shift+Space`) that automatically copies currently highlighted text into the popup on wake-up, or only manual typing?
3. **Default Magpie Model / Routing Group:** Should the app default to a specific fast model or routing group in Magpie (e.g., `group/fast`), or auto-select the first available model from `/v1/models` until changed in Settings?
4. **Free Fallback Provider:** Is the unofficial Google Translate web endpoint acceptable as the primary free fallback, or would you prefer an official free-tier API (e.g., DeepL Free / MyMemory / LibreTranslate)?
5. **Local History:** Should translations stay strictly ephemeral (nothing written to disk for privacy), or should the app keep a small local ring buffer (e.g., last 20 items)?

---

## 9. 审阅意见（2026-12-19）

**方案可行，Tauri v2 可以保留，但不建议按当前范围直接开工。** 首版先做「热键呼出 → 中文润色并翻译 → 预览 → 一键复制」，把自动回贴和第三方兜底拆出去。以下是对原版计划的只读审阅；行号指初版提交。本次未运行任何功能测试。

1. **高｜第三方兜底不能默认自动发送原文（L10、L119–121、L193、L204）。** Magpie 失败后直接把原文发往另一个服务，事后黄标不算用户同意，而且兜底只能翻译，不能补齐润色。首版不接；后续做成明确显示供应商的「仅翻译」按钮，用户点了才发送。不要把非官方 Google 接口作为默认依赖。
2. **高｜当前回贴方案可能贴错位置，也可能覆盖剪贴板（L126–133、L154–159）。** 找回原窗口句柄，不代表找回了浏览器标签页或原输入框；固定等 300 ms 也不能保证目标已经读取剪贴板。仅备份文本会丢掉图片、文件列表等格式，恢复时还可能覆盖用户刚复制的新内容。首版只复制；以后回贴应独立触发，无法确认焦点就不注入，不人为释放用户仍按着的修饰键，也不要无条件恢复剪贴板。`SetForegroundWindow` 不保证成功，`SendInput` 也受 Windows 完整性级别限制。[Microsoft：前台窗口](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setforegroundwindow) · [Microsoft：SendInput](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-sendinput)
3. **中｜先锁定 Magpie 路由，再选输出协议（L94–110、L203）。** `/api/hello` 响应和 `/v1/models` 有列表，都不能证明目标路由能稳定返回所需格式；不要默认选列表第一项。先指定一个模型组，用无敏感样例验证实际请求。JSON 并不是不能流式输出，但 Magpie 和选定模型是否支持结构化输出尚未实测。首版可以等两个字段完整并通过校验后再展示；若保留分隔标记流式预览，缺字段或输出不完整时不能当成成功。[OpenAI：结构化输出](https://developers.openai.com/api/docs/guides/structured-outputs)
4. **中｜补两条日用验收：中文输入法和请求串线（L98、L154–159、L180–193）。** 输入法选词时按 Enter 不得误提交；编辑、取消或连续提交时，旧请求即使晚到也不能覆盖新结果。建议统一 `Ctrl+Enter` 为提交，回贴另设快捷键；用请求 ID 丢弃过期回包。另把 `Alt+Space` 作为可改选项，不把它当成可靠的默认键。
5. **中｜3.5–4.5 天不能同时承诺当前所有功能（L8、L135–146、L165–174）。** 按一名开发者、Windows 构建环境和 Magpie 接口可用估算：**0.5–1 天**打通原型，**2–3 天累计**做出能日用的复制版；如果还要做回贴、第三方备选、多屏兼容和安装包，**累计按 5–8 个工作日**留预算更稳。macOS 单独估时，不先承诺 85–90% 复用；窗口焦点、辅助功能权限和打包都需要实测。

**开工前只设一个验证点：**在 Windows 上跑通「热键 → 中文输入法 → 指定 Magpie 模型组 → 两份结果 → 复制」，记录短句的首字延迟和译文可复制时间。把原定的 1–3 秒当成待验证的体验目标，不当成承诺。

---

## 10. Finalized v1 Decisions & Live Smoke Test (2026-12-19)

### Locked v1 Scope & Technical Decisions

1. **Global Hotkey (`platform/windows.rs`):**
   - **Default:** Double-tap Right Ctrl (`VK_RCONTROL` / `ControlRight`).
   - **Implementation:** Low-level Windows keyboard hook (`SetWindowsHookExW` / `WH_KEYBOARD_LL`) rather than `RegisterHotKey` / `tauri-plugin-global-shortcut` alone, since standard hotkey APIs do not support modifier double-taps.
   - **Trigger Rules:** Two clean key-down + key-up taps of `VK_RCONTROL` within `300 ms` (configurable), each tap duration `< 250 ms`; any other key pressed in between cancels/resets the state machine (preventing misfires on `RCtrl+C`, etc.).
   - **Fallback & Config:** Configurable in Settings with standard key-combo fallback (via `tauri-plugin-global-shortcut`) if Right Ctrl is unavailable, plus startup notification if hook/shortcut registration fails.
2. **Window Lifecycle & Blur-to-Hide:**
   - **Blur-to-Hide:** Enabled by default (`true`), with a `150–200 ms` grace period after showing the window before honoring blur events (preventing focus-race flicker and IME candidate-window misfires).
   - **Pin / Always-on-Top:** Header toggle temporarily suspends blur-to-hide when pinned for side-by-side reference.
   - **Manual Dismiss & Tray:** `Esc` cancels an active stream or hides the window; `CloseRequested` (`Alt+F4`) hides to tray instead of exiting; enforce `tauri-plugin-single-instance` and declare `src-tauri/capabilities/`.
   - **Shortcuts:** `Ctrl+Enter` strictly submits (guarded against Chinese IME `isComposing`); `Ctrl+Tab` or `Alt+1..4` cycles tone presets (do not hijack `Tab`).
3. **Magpie Backend (`llm/magpie.rs`):**
   - **Base URL:** `http://127.0.0.1:3425/v1` (OpenAI-compatible, configurable via `MAGPIE_BASE_URL`; loopback-validated by default).
   - **Target Model:** `group/translate` (Magpie order routing group: DeepSeek V4.1 Flash → Helium → fallback; configurable via `MAGPIE_MODEL`). **Action required before v1 launch:** create `group/translate` in local Magpie (currently returns `404` on `magpie v0.1.6743`).
   - **Auth Token:** Optional on local loopback (`MAGPIE_API_KEY`); if set, send `Authorization: Bearer <key>` (required for Docker/LAN/WSL or budgeted keys); if unset, pass a non-empty local placeholder token when required by the client/SDK. Never persist real keys in plaintext `settings.json`.
   - **Reasoning Effort:** Default to `"none"` / `"low"` (or omit) for minimal latency and cost.
   - **Timeouts & SSE Hygiene:** Ignore SSE comment lines (`: keepalive`); use a `20–25 s` first-token timeout (to tolerate slower fallback routes like Helium) and `15 s` idle-chunk timeout, with request-ID tagging to drop stale chunks.
4. **Streaming Output Protocol & Graceful Fallback (`prompt.rs`):**
   - **Format:** Stream XML-like tags (`<polished>...</polished>` and `<translation>...</translation>`), wrapping user text in `<input>...</input>`.
   - **Graceful Fallback:** Strip accidental leading/trailing markdown code fences (e.g., ```` ```xml ```` / ```` ``` ````); if `<polished>` / `<translation>` tags are missing at stream end, render the raw cleaned output into the `<translation>` pane and mark the result as unparsed/translate-only rather than failing silently. Gate Copy or show an incomplete indicator until stream completion validates cleanly.
5. **History & Persistence:**
   - **No disk persistence in v1.** Maintain an **in-memory ring buffer** (last 20–30 items, cleared on exit) with quick previous/next recall so accidental blur-to-hide never loses a recent translation.
   - **Deferred out of v1:** Auto-paste (`SendInput`) and automatic third-party web translation fallback remain out of v1 per Section 9.

### Live Magpie Smoke Test Results (2026-12-19, Windows Host `http://127.0.0.1:3425`, `magpie v0.1.6743`)

Tested with a Chinese input containing smart quotes (`“自动回贴”`), a newline, and inline code (`` `Ctrl+Enter` ``, `` `window.hide()` ``) using `stream: true` and `reasoning_effort: "none"`:

| Target Model | HTTP Status | Served Model | TTFT | Total | Tag Adherence & Notes |
| :--- | :--- | :--- | :--- | :--- | :--- |
| `group/translate` | `404 Not Found` | — | — | 1.16 s | Group does not exist yet in local Magpie; must be created before v1 launch. |
| `auto/deepseek-v4.1-flash` | `200 OK` | `group/auto-deepseek-v4-1-flash` | **1.12 s** | **1.83 s** | Clean `<polished>` + `<translation>`, no fences/preamble; quotes, newline, and inline code preserved. Note: translated `“自动回贴”` as `"auto-reply"` (context nuance). |
| `group/auto-gemini-4-helium` | `200 OK` | `group/auto-gemini-4-helium` | **13.47 s** | **14.24 s** | Clean `<polished>` + `<translation>`, no fences/preamble; quotes, newline, and inline code preserved (`"auto-paste"`). Emitted `: keepalive` SSE comment lines while waiting. |
