<div align="center">

<img src="docs/logo.png" alt="Francium Logo" width="420" />

# Francium

### A minimal, privacy-first Windows browser built in Rust on WebView2.

**Fast startup · Low-RAM architecture · Local-first privacy · Zero telemetry**

[![License](https://img.shields.io/badge/license-MIT-FF5A36?style=flat-square)](LICENSE)
[![Platform](https://img.shields.io/badge/platform-Windows%2011%2B-0078D4?style=flat-square&logo=windows11&logoColor=white)](https://www.microsoft.com/windows/windows-11)
[![Rust](https://img.shields.io/badge/built%20with-Rust-000000?style=flat-square&logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![Engine](https://img.shields.io/badge/engine-WebView2-4F8CFF?style=flat-square)](https://learn.microsoft.com/microsoft-edge/webview2/)
[![Telemetry](https://img.shields.io/badge/telemetry-zero-2ea44f?style=flat-square)](#privacy--features)
[![Tests](https://img.shields.io/badge/tests-38%20passing-2ea44f?style=flat-square)](#verification)

[**Download Installer**](https://github.com/Garvittt-API/Francium-browser/releases/latest) · [**Portable Zip**](https://github.com/Garvittt-API/Francium-browser/releases/latest) · [**Build from Source**](#build-from-source) · [**Privacy & Settings**](#privacy--features)

</div>

---

<!-- SCREENSHOT: When docs/screenshot.png is ready, uncomment the block below. -->
<!--
<div align="center">
  <img src="docs/screenshot.png" alt="Francium Browser Screenshot" width="900" />
  <br />
  <sub>Francium on Windows 11 — icon rail, rounded page viewport, shield stats, and dark theme.</sub>
</div>
-->

> **About this browser**
> Francium is a standalone native Windows browser application written in Rust and powered by Microsoft's built-in WebView2 runtime. It is not a Chromium fork and does not require a 100 GB Chromium build toolchain. It is designed to feel fast, stay light on low-end machines, and keep privacy features strictly local.

---

## Table of Contents

- [Why Francium](#why-francium)
- [Features](#features)
- [Privacy & Features](#privacy--features)
- [Download & Install](#download--install)
- [Build from Source](#build-from-source)
- [Architecture](#architecture)
- [Keyboard Shortcuts](#keyboard-shortcuts)
- [Known Limitations](#known-limitations)
- [Verification](#verification)
- [Credits & Inspiration](#credits--inspiration)
- [License](#license)

---

## Why Francium

Most modern browsers are powerful, massive, and full of background services. Francium takes the opposite approach:

- **Rust-powered shell, minimal overhead** — Native Windows windowing with `tao` + `wry`; no Electron, no embedded browser runtime bundled into the exe.
- **Low-RAM design** — One WebView2 per tab, idle tab hibernation, overlays drawn by the one rail WebView (no extra UI renderer processes), and zero background services.
- **Privacy by default — and local-only** — Built-in `!bangs`, DuckDuckGo fallback, HTTPS upgrades, tracker/ad filtering, cookie-banner hiding, and fingerprint noise. No telemetry, no remote rule downloads, no accounts.
- **Useful without clutter** — Vertical tabs, workspaces, tab groups, split view,
  reader mode, focus mode, bookmarks, local history search, and downloads —
  all rendered lightweight inside the one UI WebView.
- **Honest and open** — MIT licensed, source available, limitations documented clearly.

---

## Features

### Navigation & Address Bar
- Tabs flyout with favicons, titles, hibernation state, and close buttons; no top tab strip
- Floating address bar, hidden until you ask for it (`Ctrl + L`, `Alt + D`, the rail's
  Search button, or a new tab)
- Back, forward, reload, home and bookmark buttons under the floating address bar
- Local `!bangs` routing (resolved instantly with zero network lookup):
  `!w` Wikipedia · `!gh` GitHub · `!hn` Hacker News · `!r` Reddit · `!yt` YouTube · `!ddg` DuckDuckGo · `!mdn` MDN · `!so` Stack Overflow · `!npm` · `!crates` · `!g` Google
- Smart input parsing:
  - `!gh rust` → GitHub search
  - Plain search terms → DuckDuckGo
  - Bare domains (`github.com`) → `https://github.com`
  - `http://` → upgraded to `https://` (or blocked locally when `strict_https` is enabled)
- Session restore on close

### Privacy Shield
- **Best-effort ad & tracker blocking** — Intercepts common tracker/ad requests and hides standard ad containers via injected JS/CSS (local rules, toggleable)
- **Cookie-banner hiding** — Hides common consent/cookie banners automatically
- **Fingerprint noise** — Subtle deterministic noise on Canvas, Audio, `hardwareConcurrency`, and `deviceMemory` (does not spoof User-Agent or timezone)
- **Per-site exceptions** — "Disable blocking on this site" in the shield popover;
  excepted sites are listed, and can be removed, in Settings
- **Local shield stats** — The shield button on the rail displays blocked trackers, ads, and banners for the current session
- **Zero telemetry** — No analytics, no pings, no background network requests

### Low-RAM & Tab Management
- **Tab hibernation** — Idle background tabs are suspended/hibernated after a configurable delay (`5 / 15 / 30 min` or `Never`)
- **Vertical tabs** — A flyout beside the rail (`Ctrl + Shift + A`), or pinned as a second column
- **Workspaces & tab groups** — Organize tabs locally and hibernate an entire workspace
- **Split view** — Side-by-side view of two tabs in the same workspace without creating extra WebView processes
- **Context menu** — Right-click tab actions: Sleep tab, Sleep other tabs, Add to group, Close other tabs
- **Focus mode (`F11`)** — Hide non-essential chrome for a distraction-free single-page view

### Local Tools
- **Reader mode (`Ctrl + Shift + R`)** — Local DOM article extraction with clean typography and exit restore
- **Bookmarks** — Save current page locally with tags; searchable panel
- **Local history** — Capped local history with instant client-side search (never uploaded)
- **Settings gear** — All privacy and performance options, opened from the multicolour button at the bottom of the rail
- **Downloads** — Saved to `%USERPROFILE%\Downloads` (name conflicts become
  `name (1).ext`), with progress, cancel, show-in-folder and remove. Programs and
  scripts ask **Keep / Discard** first.

### UI & Theme
- Frameless window: no title bar and no horizontal tab strip. Minimize, maximize and
  close sit at the top right of the window
- A slim `58px` icon rail on the left; web pages float beside it with rounded corners
- Move the window by dragging empty rail space (double-click to maximize); resize from
  any edge or corner
- Menus, panels and the address bar float over the dimmed page
- Automatic Windows light/dark theme support
- Optional Glass UI (translucent panels)
- Custom Francium orange/navy logo and Windows executable icon
- Custom CSS tooltips and a labeled More menu

### Feature status

| Feature | Status | Details |
|---|---|---|
| Ad, tracker and cookie-banner blocking | Works, best effort | JS/DOM rules, not a network filter |
| Per-site shield exceptions | Works | Stored in `exceptions.json`; reload the page to apply fully |
| Downloads | Works | No pause or resume; no malware or reputation scan |
| Warning for programs and scripts | Works | `.exe .msi .bat .cmd .com .scr .ps1 .vbs .js .jar .reg`; Esc discards |
| Camera, microphone, location, clipboard read | Works | WebView2 native prompts; no custom handling |
| Notifications | Partly verified | Francium asks (Allow once / on this site / Block); saved answers are listed in Settings → Privacy; that a toast appears on screen is not verified |
| PDF files | Works | Open in the built-in viewer, which has Save and Print |
| Error page | Works for connection errors | Unknown host, refused, unreachable, timeout, offline; certificate and HTTP errors use the engine's pages |

---

## Privacy & Features

All privacy features are **local**. There is no telemetry, no background network traffic, and no remote rule list download. Every setting can be toggled from the **Settings button on the rail** or by editing `%LOCALAPPDATA%\Francium\settings.json`.

| Setting | Default | What it does |
|---|---|---------|
| `block_ads_trackers` | `true` | Best-effort JS/DOM blocking of common ad/tracker requests and hidden ad containers. |
| `hide_cookie_banners` | `true` | Hides common cookie/consent banners via injected CSS/DOM rules. |
| `fingerprint_noise` | `true` | Adds subtle deterministic noise to Canvas, Audio, `hardwareConcurrency`, `deviceMemory`. Does not spoof User-Agent or timezone. |
| `tab_hibernate_minutes` | `15` | Background tabs idle longer than this are hibernated (reloads URL on wake). Options: `5` / `15` / `30` / never. |
| `strict_https` | `false` | When `true`, blocks `http://` navigation with a local block page instead of loading. |
| `vertical_tabs` | `false` | When `true`, the tab list is pinned as a `260px` column beside the rail instead of opening as a flyout. |
| `glass_ui` | `false` | Translucent panels. |

> Changing a setting takes effect on the next page load; the JSON file is written automatically.

---

## Download & Install

### Option 1 — Windows Installer (Recommended)

1. Download `Francium-Setup-v0.1.1-win-x64.exe` from [GitHub Releases](https://github.com/Garvittt-API/Francium-browser/releases/latest).
2. Run the installer. It installs per-user to `%LOCALAPPDATA%\Programs\Francium` and creates a Start Menu shortcut.
3. Optional: choose desktop shortcut and launch-after-install in the installer.
4. Uninstall via Windows Settings → Apps. User data in `%LOCALAPPDATA%\Francium` is preserved unless you explicitly remove it.

> **Note:** The installer is currently unsigned. Windows SmartScreen may display a warning: click **More info → Run anyway**. Code signing requires a paid certificate.

### Option 2 — Portable Zip

1. Download `Francium-v0.1.1-win-x64.zip` from [GitHub Releases](https://github.com/Garvittt-API/Francium-browser/releases/latest).
2. Extract anywhere.
3. Run `Francium.exe`.

### Requirements

- **OS:** Windows 11 (64-bit)
- **Runtime:** Microsoft Edge WebView2 Runtime (pre-installed on Windows 11)
- **No .NET SDK, no Node.js, no Chromium build needed**

Exact SHA-256 checksums are published with the v0.1.1 GitHub Release.

---

## Build from Source

### Requirements

- Windows 11 (64-bit)
- Rust `1.85+` (`cargo` and `rustc` on PATH)
- WebView2 Runtime (pre-installed on Windows 11)
- Optional, for installer build: [Inno Setup 6](https://jrsoftware.org/isinfo.php)

### Commands

```powershell
git clone https://github.com/Garvittt-API/Francium-browser.git
cd Francium-browser

# Format check, tests, and release build
cargo fmt --check
cargo test
.\build.ps1

# Output: .\Francium.exe
```

### Build installer and release packages (optional)

Requires Inno Setup 6 (`ISCC.exe`):

```powershell
.\scripts\build-installer.ps1
# or build both installer + portable zip deterministically:
.\scripts\package.ps1
```

Artifacts are written to `dist/`.

---

## Architecture

Francium uses a small, transparent architecture designed for low overhead:

- **Shell:** Rust using `tao` (native window/event loop) and `wry` (WebView2 bindings)
- **Page rendering:** Microsoft Edge **WebView2** (Chromium engine pre-installed on Windows 11)
- **Tabs:** One WebView2 per tab. Background tabs are hidden or hibernated to reclaim memory.
- **Rail & overlays:** One UI WebView2 is normally a `58px` rail. Opening a menu, panel
  or the address bar stretches it over the window and raises it above the pages, so no
  extra UI process is created.
- **Window chrome:** `tao` creates an undecorated window; `src/window_chrome.rs` handles
  resize hit-testing, maximizing to the work area, DWM rounded corners, the frame colours
  and the rounded page regions (`SetWindowRgn`).
- **IPC:** JSON messages over `wry` IPC for navigation, tabs, settings, workspace persistence, and shield stats.
- **Storage (local only):**
  - `%LOCALAPPDATA%\Francium\settings.json`
  - `%LOCALAPPDATA%\Francium\session.json`
  - `%LOCALAPPDATA%\Francium\bookmarks.json`
  - `%LOCALAPPDATA%\Francium\history.json`
  - `%LOCALAPPDATA%\Francium\groups.json`
  - `%LOCALAPPDATA%\Francium\zoom.json`
  - `%LOCALAPPDATA%\Francium\downloads.json` — the last 50 downloads
  - `%LOCALAPPDATA%\Francium\exceptions.json` — sites with blocking turned off
  - `%LOCALAPPDATA%\Francium\permissions.json` — saved notification answers
  - `%LOCALAPPDATA%\Francium\ui.log` — local UI/IPC diagnostics
- **Content injection:** Reader mode extraction and privacy/fingerprint initialisation scripts only; browser chrome is never injected into untrusted pages.

---

## Keyboard Shortcuts

| Shortcut | Action |
|---|---|
| <kbd>Ctrl</kbd> + <kbd>T</kbd> | New tab |
| <kbd>Ctrl</kbd> + <kbd>W</kbd> | Close active tab |
| <kbd>Ctrl</kbd> + <kbd>L</kbd> / <kbd>Alt</kbd> + <kbd>D</kbd> | Open the address bar and select all |
| <kbd>Ctrl</kbd> + <kbd>Shift</kbd> + <kbd>A</kbd> / <kbd>Ctrl</kbd> + <kbd>K</kbd> | Open the tabs list and search it |
| <kbd>Ctrl</kbd> + <kbd>Tab</kbd> | Next tab |
| <kbd>Ctrl</kbd> + <kbd>R</kbd> / <kbd>F5</kbd> | Reload page |
| <kbd>Ctrl</kbd> + <kbd>Shift</kbd> + <kbd>R</kbd> | Toggle reader mode |
| <kbd>Alt</kbd> + <kbd>Left</kbd> / <kbd>Right</kbd> | Back / Forward |
| <kbd>F11</kbd> | Toggle focus mode |
| <kbd>F12</kbd> | Toggle offline Eruda devtools for active page |

---

## Known Limitations

Francium is intentionally minimal and uses WebView2 rather than a patched Chromium engine. Honest limitations:

- **Window edges** — The outer few pixels belong to the window frame, so pages are inset
  by `8px` even when maximized.
- **Rounded corners** — Page corners are clipped by a window region, which is not
  anti-aliased. Rounded outer window corners need Windows 11.
- **No Chromium extensions** — WebView2 does not expose Chrome extension APIs (`.crx` files are not supported).
- **No bundled Widevine / DRM** — DRM playback depends on the installed WebView2 runtime and Microsoft licensing.
- **Passkeys / WebAuthn** — Support depends on the installed WebView2 runtime and Windows.
- **Best-effort blocking** — Ad/tracker blocking uses local JS/DOM interception rather than a native network filter; some requests or first-party scripts may bypass it.
- **Fingerprint noise scope** — Covers selected APIs only; does not spoof User-Agent, language, or timezone.
- **Hibernation state** — Hibernated tabs reload their URL on wake; page state and in-page history are lost.
- **No password manager, no sync** — Francium is local-only.
- **Unsigned installer** — Windows SmartScreen warning may appear until code signing is added.
- **No SmartScreen or malware check on downloads** — SmartScreen is switched off in the
  WebView2 configuration Francium uses. The Keep / Discard question looks only at the
  file extension, so an archive or document can still carry something harmful.
- **Downloads** — No pause or resume. Quitting interrupts running downloads. Closing a
  tab keeps its page hidden until that tab's downloads finish.
- **Permissions** — Camera, microphone, location and clipboard use WebView2's own prompts.
  Only notifications are asked by Francium.
- **Notification display** — The permission is granted, but that a notification actually
  appears on screen has not been visually confirmed.
- **Saved permission answers** — Settings → Privacy lists saved notification answers and
  can remove them (the site is asked again after a reload). An answer cannot be edited in
  place, and camera, microphone, location and clipboard are not listed.
- **Shield exceptions** — They cover ad, tracker and cookie-banner blocking. Fingerprint
  noise stays on.

---

## Verification

- `cargo fmt --check`, `cargo test` and `node --check` on the UI scripts
- `.\build.ps1`
- UI smoke test with real mouse and keyboard input. It uses a temporary
  `LOCALAPPDATA` and a separate build, because normal builds never open a
  DevTools port:

```powershell
cargo build --release --features smoke-test --target-dir target\smoke
.\scripts\ui-smoke.ps1
```

---

## Credits & Inspiration

- **Helium** ([imputnet/helium](https://github.com/imputnet/helium)) — UI and privacy feature inspiration. No Helium or Chromium source code is included in Francium.
- **wry** & **tao** — Rust WebView2 bindings and native Windows windowing.
- **Microsoft Edge WebView2** — Provided by Windows 11 / Microsoft, subject to Microsoft's runtime terms.
- **Eruda 3.4.3** — MIT-licensed in-page developer tools, bundled locally
  for offline use.

See [NOTICE](NOTICE) for attribution details.

---

## License

Francium's own source code is licensed under the **MIT License**. See [LICENSE](LICENSE).

WebView2 Runtime is Microsoft software, not bundled with Francium. See [NOTICE](NOTICE).
