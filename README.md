<p align="center">
  <img src="docs/logo.png" alt="Francium logo" width="300">
  <br><br>
  <strong>Francium</strong>
  <br>
  A minimal, privacy-first Windows browser built in Rust on WebView2
</p>

![License](https://img.shields.io/badge/license-MIT-blue)
![Platform](https://img.shields.io/badge/platform-Windows%2011%2B-lightgrey)
![Rust](https://img.shields.io/badge/built%20with-Rust-orange)
![WebView2](https://img.shields.io/badge/engine-WebView2-blue)
![Build](https://img.shields.io/badge/build-passing-brightgreen)

## Screenshot

![Francium screenshot](docs/screenshot.png)

*An authentic screenshot will be added when one is available.*
<!-- TODO: add docs/screenshot.png -->

## Why Francium

- Native Windows browser written in Rust with tao and wry on Microsoft WebView2.
- Minimal toolbar, compact tabs, fixed 72px chrome, and a clean New Tab page.
- Privacy tools are local: !bangs, HTTPS handling, blocking, fingerprint noise,
  and session shield statistics.
- Low-RAM features include tab hibernation, a toolbar-hosted sidebar, and
  split view without extra WebView2 processes.
- Local-first organization with workspaces, groups, bookmarks, and history.
- Open source under the MIT license with zero telemetry and no updater.

## Features

**Navigation**

- One WebView2 per tab, flicker-free switching, session restore, and a fixed
  72px toolbar.
- Pill address bar, back, forward, reload, home, and New Tab.
- Ctrl+T, Ctrl+W, Ctrl+L, Ctrl+Tab, Ctrl+R, Ctrl+Shift+R, Alt+Left,
  Alt+Right, F5, F11, and F12 shortcuts.

**Privacy**

- Local bangs: `!w`, `!gh`, `!hn`, `!r`, `!yt`, `!ddg`, `!mdn`, `!so`,
  `!npm`, `!crates`, and `!g`.
- DuckDuckGo fallback, bare-domain `https://` prefix, HTTPS upgrade, and
  optional strict HTTPS block page.
- Best-effort JS/DOM ad and tracker blocking and cookie-banner hiding.
- Deterministic Canvas, Audio, `hardwareConcurrency`, and `deviceMemory`
  noise. User-Agent and timezone are not spoofed.
- Local shield statistics with no external stats service.

**Performance**

- Background tab hibernation destroys idle WebView2 views and recreates the
  URL when the tab is selected.
- Choose 5, 15, 30 minutes, or never in settings.
- No extra WebView2 process is created for sidebar, settings, or library UI.

**Tabs and UI**

- Vertical sidebar with pin, hover reveal, local tab filter, workspaces,
  tab groups, and hibernated-tab state.
- Split view with a draggable divider and persisted ratio.
- Focus mode hides other tabs and the sidebar; F11 toggles compact mode.
- Reader mode transforms a page locally with Ctrl+Shift+R.
- Light/dark theme follows Windows appearance.

**Local tools**

- Bookmarks with optional tags and client-side search.
- Capped local history with client-side full-text search.
- Workspaces, groups, bookmarks, history, session, and settings stored as
  local JSON files under `%LOCALAPPDATA%\Francium`.

## Download

### Windows installer

Download `Francium-Setup-v<VERSION>-win-x64.exe` from the
[GitHub Releases page](https://github.com/Garvittt-API/Francium-browser/releases),
run it, and launch Francium. The installer is per-user and does not require
administrator access.

### Portable zip

Download `Francium-v<VERSION>-win-x64.zip`, extract it, and run `Francium.exe`.

Francium requires Windows 11 and the Microsoft WebView2 runtime. Windows 11
includes WebView2.

## Build from source

Requires Windows 11 and Rust 1.85 or newer because the project uses edition 2024.

```powershell
git clone https://github.com/Garvittt-API/Francium-browser.git
cd Francium-browser
.\build.ps1
cargo test
cargo fmt --check
```

The build produces `Francium.exe` in the repository root.
The current source suite contains 17 Rust tests.

To build the Windows installer, install Inno Setup 6 and run:

```powershell
.\scripts\build-installer.ps1
```

The setup file is written to `dist\Francium-Setup-v0.1.0-win-x64.exe`.

## Privacy & features

All privacy features are local. No telemetry, no background network requests,
and no remote rule downloads. Every setting is toggleable from the toolbar
settings gear or by editing `%LOCALAPPDATA%\Francium\settings.json`.

| Setting | Default | What it does |
|---|---:|---|
| `block_ads_trackers` | true | Best-effort JS/DOM blocking of common ad and tracker requests plus hidden ad containers. |
| `hide_cookie_banners` | true | Hides common consent/cookie banners via injected CSS/DOM rules. |
| `fingerprint_noise` | true | Adds small deterministic noise to Canvas, Audio, hardwareConcurrency, deviceMemory. Does not spoof User-Agent or timezone. |
| `tab_hibernate_minutes` | 15 | Background tabs idle longer than this are hibernated (reloads URL on wake). Options: 5 / 15 / 30 / never. |
| `strict_https` | false | If true, blocks http:// navigation with a local block page instead of loading. |

Changing a setting takes effect on the next page load; the JSON file is written
automatically.

## Architecture

Francium uses Rust, tao, and wry for a native Windows window and Microsoft
WebView2. One WebView2 renders each live tab. The fixed toolbar is a separate
HTML/CSS/JS WebView2 embedded with `include_str!`.

Sidebar, settings, bookmarks/history, workspaces, and context menus are rendered
inside the existing toolbar WebView2. When an overlay opens, that toolbar
WebView2 expands to the full client area while its top bar remains fixed at
72px. Content WebViews remain page-only; reader mode is the sole content-page
injection.

Rust and the toolbar communicate through wry IPC. Tabs, settings, workspaces,
groups, bookmarks, history, and session state use local JSON files.

## Keyboard shortcuts

| Shortcut | Action |
|---|---|
| Ctrl+T | Open a new tab |
| Ctrl+W | Close the active tab |
| Ctrl+L | Focus and select the address bar |
| Ctrl+Tab | Switch to the next tab |
| Ctrl+R | Reload the active tab |
| Ctrl+Shift+R | Toggle reader mode |
| Alt+Left | Go back |
| Alt+Right | Go forward |
| F5 | Reload the active tab |
| F11 | Toggle compact mode |
| F12 | Open developer tools |

## Known limitations

- No Chromium extensions; WebView2 does not expose Chrome extension APIs.
- No bundled Widevine or DRM playback; playback depends on the installed
  WebView2 runtime.
- Passkeys and WebAuthn depend on the installed WebView2 runtime.
- Ad/tracker blocking is best-effort JS/DOM handling, not a native network
  filter; some requests may bypass it.
- Fingerprint noise covers selected APIs only and does not spoof User-Agent
  or timezone.
- Tab hibernation reloads the URL on wake, losing page state and that WebView's
  in-page history.
- No password manager and no sync.
- The installer is unsigned. Windows SmartScreen may show a warning until a
  code-signing certificate is used.

## Credits

- [Helium](https://github.com/imputnet/helium) for UI inspiration and feature
  research.
- [wry](https://github.com/tauri-apps/wry) and
  [tao](https://github.com/tauri-apps/tao) crates.
- Microsoft WebView2.

Francium is independent and does not include Helium or Chromium source.

## License

Francium is licensed under the MIT license; see [LICENSE](LICENSE). WebView2 is
Microsoft's runtime; see [NOTICE](NOTICE).

Built by Francium contributors.
