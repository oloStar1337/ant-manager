# Ant Manager

**Language:** English | [Русский](README.ru.md)  
**Author:** oloStar1337 • **Version:** 0.6.0 • **Platform:** Windows x64 • **License:** [MIT](LICENSE)

Open-source native Windows desktop manager for **Antigravity**: multi-account switching, real-time Gemini & Claude/GPT quota tracking, automatic account switching, isolated per-account proxies with a local auth relay, and a built-in patcher & watchdog. Built in Rust (`egui` + GLSL Liquid Glass UI) as a single ~8.3 MB binary with zero Electron or runtime dependencies.

## Download & Run

Grab the prebuilt Windows executable from [**Releases**](https://github.com/oloStar1337/ant-manager/releases/latest):
- **`AntManager.exe`** — standalone binary, just download and double-click to run.
- **`AntManager-v0.6.0-win32-x64.zip`** — portable archive (`AntManager.exe`, `README`, `LICENSE`).

Or run locally with `start.bat` / `target\release\AntManager.exe`.

## Features

**Accounts & Quotas**
- Add Google accounts via OAuth or import the currently signed-in system account.
- One-click switching for **Antigravity App**, **Antigravity IDE**, and **CLI (`agy`)**.
- Live **Gemini** and **Claude / GPT** quota meters (**Weekly** & **5-hour** windows), reset countdowns, and subscription tier detection (`Pro` / `Ultra` / `Free` with tooltip details).
- Google account avatars fetched and cached locally.
- Responsive **2-column** card layout on wide screens (`>= 1460 px`).
- Smart low-quota alert banner when the active account drops below `15%`, with one-click switch to the best available account.

**Auto-Switch & Notifications** *(Settings tab)*
- Automatically switches when the running client's watched quota drops to the configurable threshold (`1% / 5% / 10% / 15% / 20%`, default **`5%`**) to an eligible account with `>= threshold + 10%` remaining and no depleted watched models (preventing ping-pong loops).
- Filter watched models (Gemini default / Claude & GPT / All models) and choose which accounts participate.
- Local **Auto-Switch History** log visible in Settings.
- **Quota Recovery Toast**: notifies you when a previously exhausted model recovers (`>= 95%`).

**Per-Account Proxy & Local Auth Relay**
- Assign an isolated proxy per account: `host:port`, `host:port:user:pass`, `user:pass@host:port`, `http://`, `socks5://`, `socks5h://`.
- **Local HTTP / SOCKS5 Relay** (`src/proxy_relay.rs`): for authenticated proxies (`user:pass`), Ant Manager spins up an authenticated local `127.0.0.1` relay for Antigravity's Chromium process (`--proxy-server`) while passing full upstream credentials via `HTTP_PROXY`/`HTTPS_PROXY`/`ALL_PROXY` to `language_server.exe`. Unauthenticated local proxies such as **Throne** (`127.0.0.1:2080`) connect directly without modifying Windows system proxy settings.
- Single and batch **"Check Proxy"** actions verify real HTTPS reachability to Google and display exit IP country & latency (`US • 112 ms`).
- **"Bulk Proxy"** panel to paste or import a `.txt` list, distribute top-to-bottom across accounts, or export active proxies. Passwords stay masked in the UI.

**Built-in Patcher & Watchdog** *(Patcher tab, `v1.3.9` signatures)*

| Component | Patched Behavior | Backup |
|---|---|---|
| Antigravity IDE | `main.js`: `isGoogleInternal → true`, cache cleanup | `.bak` |
| Antigravity 2.0 | `language_server` binary (`x64 disp8` + `disp32`, `arm64`) | `.agybak` |
| Antigravity CLI (`agy`) | `agy` binary | `.agybak` |
| VS Code Extension | extension `extension.js` | `.vscodebak` |

- **Patch Watchdog**: verifies patched components on startup and every 30 minutes, highlights the Patcher tab if an update overwrote a patch, and optionally auto-repatches when Antigravity is closed.
- Automatically refreshes stale backups of a different file size after updates; one-click **Restore** rollback.

**System Tray** (`src/tray.rs`, `src/tray_popup.rs`)
- Closing or minimizing hides the app to the Windows tray; launching a second instance focuses the existing window.
- Right-clicking the tray icon opens a minimalist **Liquid Glass** vertical menu (`Show Window`, account list with active checkmark `✓` and live `G XX% · C YY%` quotas, `Refresh Quotas`, `Auto-switch on limit`, `Run with Windows`, `Exit`).
- Supports silent tray startup on Windows login (`AntManager.exe --tray`) and native Windows toast notifications.

**Liquid Glass UI & Localization**
- Full **English & Russian UI** (`src/i18n.rs`) with automatic Windows OS language detection and manual `Auto / Русский / English` toggle in Settings (applies to all tabs, toasts, and tray menu).
- Custom GLSL shader glass lens effects (`src/lens.rs`) with 4× MSAA and animated background waves (automatically paused when minimized to tray).
- Choose wave speed (**Off / Calm / Lively**), 4 color palettes (**Tahoe / Aurora / Sunset / Ocean**), and smooth **Dark / Light** theme switching.
- Custom frameless glass titlebar with drag, edge resize, and DWM rounded corners.

## Data Storage

All local data is stored in `%USERPROFILE%\.antigravity-agent\`:

| Path | Contents |
|---|---|
| `cloud_accounts.db` | Accounts and OAuth tokens (SQLite; tokens encrypted with Windows DPAPI) |
| `ant_manager_rs_config.json` | Manager settings & preferences |
| `auto_switch_history.json` | Auto-switch event log (last 30 entries) |
| `ant_manager_crash.log` | Crash log (created only if an unhandled panic occurs) |
| `avatars\` | Cached Google profile avatars |

## Build from Source

Quick build:
```bat
build.bat
```
Build portable release archive (`release\AntManager-v0.6.0-win32-x64.zip`):
```bat
build.bat release
```
Manual build & tests:
```bash
cargo +stable-x86_64-pc-windows-gnu build --release
powershell -ExecutionPolicy Bypass -File tools\embed-icon.ps1
cargo +stable-x86_64-pc-windows-gnu test
```

> **Requires MinGW-w64.** The `windows-gnu` toolchain uses `gcc`/`dlltool`/`windres` (WinLibs: `winget install BrechtSanders.WinLibs.POSIX.UCRT`).  
> Icons are generated via `powershell -File tools\make-icon.ps1 -outDir images` (`images\icon.png` & `images\icon.ico`, 9 sizes).

## Project Structure

```
src/
  main.rs         frameless window, icon, DWM effects
  ui/             UI modules (tabs, glass lens surface, widgets, avatars)
  tray.rs         tray icon, notifications & single-instance guard
  tray_popup.rs   minimalist Win32 DIB + ClearType Liquid Glass tray menu
  proxy_relay.rs  local HTTP/SOCKS5 relay for authenticated proxies
  crypto.rs       DPAPI token encryption
  lens.rs         GLSL Liquid Glass shader (blur, refraction, specular highlights)
  crash.rs        crash logger (ant_manager_crash.log) & error dialog
  runtime.rs      account switching, proxies & process orchestration
  quota.rs        quota API client & auto-switch candidate scoring
  patcher.rs      component discovery, binary/JS patching & backup restore
  oauth.rs        Google OAuth sign-in flow
  db.rs           SQLite account storage
  config.rs       settings, paths & Windows autostart
  win_cred.rs     Windows Credential Manager integration
  protobuf.rs     minimal protobuf encoder/decoder for Antigravity state
```

## License

This is an open-source project licensed under the **MIT License** — see [LICENSE](LICENSE) for details.
