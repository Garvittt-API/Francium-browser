
<div align="center">

<img src="docs/logo.png" alt="Francium Logo" width="380" />

# Francium

### A minimalist, privacy-first Windows browser built in Rust on WebView2.

**Vertical-rail UI · Rounded frameless viewport · Local-first privacy · Zero telemetry**

[![License](https://img.shields.io/badge/License-MIT-FF5A36?style=for-the-badge)](LICENSE)
[![Platform](https://img.shields.io/badge/Platform-Windows%2011%2B-0078D4?style=for-the-badge&logo=windows11&logoColor=white)](https://www.microsoft.com/windows/windows-11)
[![Rust](https://img.shields.io/badge/Built%20with-Rust-000000?style=for-the-badge&logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![WebView2](https://img.shields.io/badge/Engine-WebView2-4F8CFF?style=for-the-badge)](https://learn.microsoft.com/microsoft-edge/webview2/)
[![Tests](https://img.shields.io/badge/Tests-37%20Passing-2EA44F?style=for-the-badge&logo=githubactions&logoColor=white)](#-verification)
[![Telemetry](https://img.shields.io/badge/Telemetry-Zero-00C853?style=for-the-badge)](#-privacy--features)

<br />

<!-- ONE-CLICK DIRECT DOWNLOAD BUTTONS -->
[![Download Installer](https://img.shields.io/badge/⬇_Download_Installer-Francium--Setup--v0.1.2--win--x64.exe-FF5A36?style=for-the-badge&logo=windows11&logoColor=white)](https://github.com/Garvittt-API/Francium-browser/releases/latest/download/Francium-Setup-v0.1.2-win-x64.exe)
[![Download Portable Zip](https://img.shields.io/badge/⬇_Download_Portable-Francium--v0.1.2--win--x64.zip-2EA44F?style=for-the-badge&logo=archive&logoColor=white)](https://github.com/Garvittt-API/Francium-browser/releases/latest/download/Francium-v0.1.2-win-x64.zip)
[![All Releases](https://img.shields.io/badge/View_All_Releases-GitHub-181717?style=for-the-badge&logo=github&logoColor=white)](https://github.com/Garvittt-API/Francium-browser/releases)

[**Build from Source**](#-build-from-source) · [**Settings & Privacy**](#-privacy--features) · [**Keyboard Shortcuts**](#-keyboard-shortcuts)

</div>

---

<!-- Uncomment once docs/screenshot.png is added -->
<!--
<p align="center">
  <img src="docs/screenshot.png" alt="Francium Browser" width="920" />
  <br />
  <sub>Francium v0.1.2 — frameless vertical icon rail, rounded viewport, and floating panels on Windows 11.</sub>
</p>
-->

> **Not another Chromium fork.** Francium is a standalone native Windows app written in Rust and powered by Microsoft's built-in WebView2 runtime. No 100 GB Chromium build tree. No Electron. No background telemetry.

---

## ✦ Why Francium?

| | Francium | Typical Heavy Browsers |
|---|---|---|
| **UI Shell** | Native Rust (`tao` + `wry`) | Electron / massive UI stack |
| **Engine** | Windows built-in WebView2 | Bundled Chromium / custom build |
| **Installer Size** | ~2.7 MB | 80–150 MB |
| **Telemetry / Pings** | **Zero** — strictly local | Analytics, experiments, phone-home |
| **UI Philosophy** | Frameless vertical rail + rounded viewport | Cluttered top bars & toolbars |
| **Ad / Tracker Filtering** | Built-in local JS/DOM shield | Optional extension / none |

---

## ✦ What's New in v0.1.2 — Vertical Rail Redesign

- **Frameless Windows 11 window** with native DWM rounded corners and custom `— □ ✕` window controls in their own top strip, so they never cover a page.
- **Slim 58px left vertical icon rail** with back, forward, reload and home, replacing the old top toolbar and horizontal tab strip.
- **Rounded floating content viewport** inset 8px with real Win32 rounded regions (`SetWindowRgn`).
- **Floating panels & cards**:
  - Vertical **Tabs & Workspaces** flyout with favicons, hibernation dimming, and sleep actions
  - `Ctrl+L` **floating omnibox** with local `!bangs`
  - **Privacy Shield** popover with live session counts
  - **Downloads** card, **Bookmarks & Local History** card, **Settings** modal, and **More** menu
- **8-edge / 8-corner resizing**, work-area-aware maximize, drag-to-move on empty rail area, double-click to maximize.
- **No giant circular hover rings**, no ugly native white tooltips — compact 30px rounded-square buttons with custom dark/light CSS tooltips.
- **37/37 Rust tests** + Windows real-input UI smoke test passing.

---

## ⬇ Download & Install

Click a button to download directly from the latest GitHub Release:

| Package | Direct Download | Recommended Use |
|---|---|---|
| **Windows Installer** | [![Download Setup](https://img.shields.io/badge/Download-.exe-FF5A36?style=flat-square&logo=windows11&logoColor=white)](https://github.com/Garvittt-API/Francium-browser/releases/latest/download/Francium-Setup-v0.1.2-win-x64.exe) `Francium-Setup-v0.1.2-win-x64.exe` | **Recommended** — per-user install (`%LOCALAPPDATA%\Programs\Francium`), Start Menu shortcut |
| **Portable Zip** | [![Download Zip](https://img.shields.io/badge/Download-.zip-2EA44F?style=flat-square&logo=archive&logoColor=white)](https://github.com/Garvittt-API/Francium-browser/releases/latest/download/Francium-v0.1.2-win-x64.zip) `Francium-v0.1.2-win-x64.zip` | **Portable** — extract anywhere and run `Francium.exe` |

**Requirements**
- Windows 11 (64-bit)
- Microsoft Edge WebView2 Runtime *(pre-installed on Windows 11)*
- No .NET SDK, no Node.js, no Chromium toolchain required to run

> **SmartScreen note:** The installer is currently unsigned. If Windows shows *"Windows protected your PC"*, click **More info → Run anyway**.

<details>
<summary><b>SHA-256 Checksums (v0.1.2)</b></summary>

```text
Francium-Setup-v0.1.2-win-x64.exe
<SETUP_SHA256>

Francium-v0.1.2-win-x64.zip
<ZIP_SHA256>
```
</details>

---

## ✦ Features

<details open>
<summary><b>Navigation & Address Omnibox</b></summary>

- **Floating omnibox** opens with `Ctrl+L`, the rail Search icon, or on New Tab
- **Local `!bangs`** resolved instantly with zero network lookup:

  | Bang | Destination | Bang | Destination |
  |---|---|---|---|
  | `!w` | Wikipedia | `!ddg` | DuckDuckGo |
  | `!gh` | GitHub | `!mdn` | MDN Web Docs |
  | `!hn` | Hacker News | `!so` | Stack Overflow |
  | `!r` | Reddit | `!npm` | npm |
  | `!yt` | YouTube | `!crates` | Crates.io |
  | `!g` | Google | | |

- Plain search terms → **DuckDuckGo**
- Bare domains (`github.com`) → `https://github.com`
- `http://` → upgraded to `https://` (or blocked locally when `strict_https` is ON)
- Session restore across restarts
</details>

<details>
<summary><b>Privacy Shield — Local Only</b></summary>

- **Best-effort ad & tracker blocking** (injected JS/DOM rules for common ad/tracker domains & containers)
- **Cookie-banner hiding** for common consent popups
- **Deterministic fingerprint noise** on Canvas, Audio, `hardwareConcurrency`, and `deviceMemory`
- **Privacy Shield popover** showing live session `Trackers / Ads / Banners` counts
- **Zero telemetry** — no analytics, no pings, no background requests, no remote rule downloads
</details>

<details>
<summary><b>Low-RAM & Tab Management</b></summary>

- **One WebView2 per tab** + toolbar-hosted overlays *(no extra UI processes)*
- **Tab hibernation** after configurable idle time (`5 / 15 / 30 min` or `Never`)
- **Vertical Tabs & Workspaces** flyout / pinned mode (`vertical_tabs` setting)
- **Tab groups** + right-click context actions *(Sleep tab, Sleep others, Add to group, Close others)*
- **Split View** — side-by-side tabs in the same workspace with draggable divider
- **Focus Mode (`F11`)** — hides rail/extra chrome for a clean distraction-free view
</details>

<details>
<summary><b>Local Tools & UI Polish</b></summary>

- **Reader Mode (`Ctrl + Shift + R`)** — local DOM article extraction & clean typography
- **Bookmarks & Local History** — searchable local library panel
- **Downloads card** — local download metadata panel with remove / clear / open-folder actions
- **Auto Light / Dark Theme** following Windows theme
- **Custom CSS tooltips** + compact rounded-square controls
- **Local diagnostics** in `%LOCALAPPDATA%\Francium\ui.log`
</details>

---

## ✦ Privacy & Features

All privacy features run **100% locally**. No telemetry, no background network calls, no remote filter updates.

Every setting can be changed from the **Settings orb** at the bottom of the rail or by editing `%LOCALAPPDATA%\Francium\settings.json`.

| Setting | Default | Description |
|---|---|---|
| `block_ads_trackers` | `true` | Best-effort JS/DOM blocking of common ad/tracker requests & containers. |
| `hide_cookie_banners` | `true` | Hides common cookie/consent banners via injected CSS/DOM rules. |
| `fingerprint_noise` | `true` | Subtle deterministic noise on Canvas, Audio, `hardwareConcurrency`, `deviceMemory`. Does **not** spoof User-Agent or timezone. |
| `tab_hibernate_minutes` | `15` | Background tabs idle longer than this are hibernated. Options: `5`, `15`, `30`, or `never`. |
| `strict_https` | `false` | When `true`, blocks `http://` navigation with a local block page. |
| `vertical_tabs` | `false` | `false` = floating tabs flyout; `true` = pinned vertical tabs column. |

---

## ⌨ Keyboard Shortcuts

| Shortcut | Action |
|---|---|
| `Ctrl + T` | New tab |
| `Ctrl + W` | Close active tab |
| `Ctrl + Shift + T` | Reopen last closed tab |
| `Ctrl + L` / `Alt + D` | Open floating address omnibox |
| `Ctrl + Tab` | Switch to next tab |
| `Ctrl + R` / `F5` | Reload active page |
| `Ctrl + Shift + R` | Toggle Reader Mode |
| `Alt + Left` / `Alt + Right` | Back / Forward |
| `F11` | Toggle Focus Mode |
| `F12` | Toggle developer panel |

---

## 🏗 Architecture

```text
┌──────────────────────────────────────────────────────────────┐
│  Native Windows 11 Frameless Window (Rust + tao)             │
│  DWM rounded outer corners · Win32 edge/corner resize        │
├─────────────┬────────────────────────────────────────────────┤
│ 58px Rail   │  Rounded Content Viewport (8px inset)          │
│ (Shell      │  Content WebView2 per tab                      │
│  WebView2)  │  (WebView2 child HWND + SetWindowRgn corners)  │
│             │                                                │
│ Rail Icons: │  Floating Overlays expand Shell WebView2       │
│ Tabs        │  above content (HWND_TOP + scrim)              │
│ Search      │                                                │
│ Library     │  IPC via wry json messages                     │
│ Downloads   │                                                │
│ Shield      │  Local storage in %LOCALAPPDATA%\Francium\     │
│ Reader      │   settings.json · session.json · ui.log        │
│ More        │   bookmarks.json · history.json · groups.json  │
│ Settings    │                                                │
└─────────────┴────────────────────────────────────────────────┘
```

- **Shell:** Rust (`tao` window/event loop + `wry` WebView2 bindings)
- **Rendering:** Microsoft Edge WebView2 (Chromium engine pre-installed on Windows 11)
- **Browser chrome:** Never injected into content pages *(only reader mode & privacy initialisation scripts)*
- **Packaging:** Inno Setup 6 per-user installer + deterministic portable zip

---

## 🛠 Build from Source

**Requirements:** Windows 11 (64-bit), Rust `1.75+`, WebView2 Runtime.

```powershell
git clone https://github.com/Garvittt-API/Francium-browser.git
cd Francium-browser

# If PowerShell blocks unsigned scripts for this session:
Set-ExecutionPolicy -Scope Process -ExecutionPolicy Bypass

cargo fmt --check
cargo test
.\build.ps1
```

Output: `.\Francium.exe`

### Build Installer & Release Packages

Requires [Inno Setup 6](https://jrsoftware.org/isinfo.php) (`ISCC.exe`):

```powershell
.\scripts\build-installer.ps1   # builds installer only
.\scripts\package.ps1           # builds installer + portable zip + hashes
```

Artifacts are written to `dist/`.

---

## ✅ Verification

- `cargo fmt --check` — passed
- `cargo test` — **37/37 passed**
- `node --check ui/*.js` — passed
- `.\build.ps1` — passed
- **Windows CI UI smoke test (real mouse + keyboard)** — passed:
  - Every rail button visibly opens its card/modal above content
  - `Ctrl+L` omnibox + `!gh rust` navigation works
  - Resizing from all 8 edges/corners works
  - Minimize / maximize / close controls work
  - Clean exit saves `session.json` + `settings.json`

---

## ⚠ Known Limitations

- **Unsigned installer:** SmartScreen may warn until a code-signing certificate is used.
- **WebView2 engine limits:** No Chromium `.crx` extensions, no bundled Widevine/DRM; Passkeys/WebAuthn depend on installed WebView2 runtime.
- **Best-effort blocking:** JS/DOM interception rather than native network filtering — some requests/scripts may bypass it.
- **Fingerprint noise scope:** Covers selected APIs only; no User-Agent or timezone spoofing.
- **Hibernation:** Waking a hibernated tab reloads its URL and resets in-page state/history.
- **UI details:** Rounded content corners via Win32 region are not anti-aliased at the pixel edge; content WebViews are inset 8px; drag starts after a few pixels so double-click maximize stays reliable.
- **Local only:** No password manager, no sync, no accounts.

---

## 🙏 Credits & License

- Inspired by **[Helium](https://github.com/imputnet/helium)** for minimal privacy-first browser UX. No Helium or Chromium source code is included.
- Built with **[wry](https://github.com/tauri-apps/wry)**, **[tao](https://github.com/tauri-apps/tao)**, and **Microsoft Edge WebView2**.
- **License:** [MIT](LICENSE) for Francium source code. See [NOTICE](NOTICE) for third-party runtime attribution.

<div align="center">
  <sub>Built for Windows 11 · Minimal by design · Local by default</sub>
</div>
