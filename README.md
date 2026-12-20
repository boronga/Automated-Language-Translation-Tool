# Automated Language Translation Tool

Lightweight, keyboard-first desktop utility built with **Tauri v2 (Rust + React + TypeScript + Tailwind)** that polishes and translates text via a local **Magpie** OpenAI-compatible gateway.

## Features (v1)
- **Global Wake-Up:** Double-tap **Left Ctrl** (default on Windows & macOS; configurable to Right Ctrl or a standard shortcut fallback in Settings).
- **Live Dual-Pane Streaming:** Streams `<polished>` and `<translation>` from Magpie (`group/translate`) with graceful fallback if tags are omitted.
- **Blur-to-Hide & Pin:** Hides automatically on focus loss (with 180 ms post-show grace period + 50 ms debounce), suspended when **Pin** is active or Settings is open.
- **Privacy-First In-Memory History:** Keeps the last 25 translations in memory (`Alt+Left` / `Alt+Right`), cleared on exit—nothing written to disk.

## Windows Setup & Run
Prerequisites: Node.js 22+, Rust (`x86_64-pc-windows-msvc`), Visual Studio 2022 C++ Build Tools, WebView2 Runtime, and local Magpie (`http://127.0.0.1:3425/v1`).

```powershell
npm install
npm run tauri dev     # Development
npm run tauri build   # NSIS / MSI installer
```

## MacBook M1 (Apple Silicon `aarch64-apple-darwin`) Setup & Run
Tauri v2 requires building natively on macOS.

1. **Install prerequisites (one-time):**
   ```bash
   xcode-select --install
   curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
   source "$HOME/.cargo/env"
   brew install node@22
   ```
2. **Run or build `.app` / `.dmg`:**
   ```bash
   npm install
   npm run tauri dev     # Development
   npm run tauri build   # Outputs .app & .dmg under src-tauri/target/release/bundle/
   ```
3. **Magpie Backend:**
   - Recommended: run Magpie locally on the MacBook (`http://127.0.0.1:3425/v1`).
   - Remote Magpie: use an encrypted transport (HTTPS, SSH tunnel, or Tailscale) and set `MAGPIE_BASE_URL` + `MAGPIE_API_KEY`—avoid plaintext LAN HTTP.
4. **Enable Double-Tap Left Control (one-time):**
   - Grant **Input Monitoring** permission in **System Settings → Privacy & Security → Input Monitoring** for the app (or Terminal when running `npm run tauri dev`), then restart. Without permission, the app still launches and automatically uses the standard shortcut fallback (`Alt+Shift+Space`).
