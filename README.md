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

- Built in Rust with a native Windows window and Microsoft WebView2 for page rendering.
- Keeps the browser UI compact: tabs, an address bar, and a clean New Tab page.
- Includes local privacy tools such as ad and tracker blocking, fingerprint noise, bangs,
  and HTTPS upgrades.
- Open source under the MIT license, with no Francium telemetry or updater.

## Features

**Navigation**

- Tabs, a pill-shaped address bar, back, forward, reload, home, and session restore.
- Shortcuts: Ctrl+T, Ctrl+W, Ctrl+L, Ctrl+Tab, Ctrl+R, Ctrl+Shift+R,
  Alt+Left, Alt+Right, F5, F11, and F12.

**Privacy**

- Locally resolved bangs: `!w`, `!gh`, `!hn`, `!r`, `!yt`, `!ddg`, `!mdn`, `!so`, `!npm`,
  `!crates`, and `!g`.
- DuckDuckGo search fallback for ordinary search terms.
- Best-effort ad and tracker blocking, cookie-banner hiding, and deterministic fingerprint noise.
- HTTPS upgrade by default, with optional strict HTTPS blocking.
- Local session totals and top blocked-domain statistics.

**Performance**

- Hibernates idle background tabs after 15 minutes by default. Choose 5, 15, 30 minutes, or never.

**Interface**

- Light and dark themes follow the Windows theme.
- A vertical tab sidebar supports pinning, hover reveal, workspaces, tab groups,
  and local tab filtering.
- Split view places two tabs side by side with a draggable divider and persisted ratio.
- Reader mode extracts article text into a lightweight local typography view.
- Focus mode hides other tabs and the sidebar for a clean single-page view.
- F11 toggles compact mode, hiding non-essential toolbar controls.
- Minimal New Tab page with search and quick links.
- The toolbar settings gear controls the privacy, HTTPS, and hibernation settings.

**Local organization**

- Save bookmarks with optional tags and search them locally.
- Search the capped local visit history without a server or remote lookup.
- Workspaces and tab groups persist in `%LOCALAPPDATA%\Francium\groups.json`.
- Sleep a tab, other tabs, or a complete workspace through the existing hibernation
  mechanism.

## Privacy & features

All privacy features are local. No telemetry, no background network requests, no remote rule
downloads. Every setting is toggleable from the toolbar settings gear or by editing
%LOCALAPPDATA%\Francium\settings.json.

| Setting | Default | What it does |
|---|---:|---|
| `block_ads_trackers` | true | Best-effort JS/DOM blocking of common ad and tracker requests plus hidden ad containers. |
| `hide_cookie_banners` | true | Hides common consent/cookie banners via injected CSS/DOM rules. |
| `fingerprint_noise` | true | Adds small deterministic noise to Canvas, Audio, hardwareConcurrency, deviceMemory. Does not spoof User-Agent or timezone. |
| `tab_hibernate_minutes` | 15 | Background tabs idle longer than this are hibernated (reloads URL on wake). Options: 5 / 15 / 30 / never. |
| `strict_https` | false | If true, blocks http:// navigation with a local block page instead of loading. |

Changing a setting takes effect on the next page load; the JSON file is written automatically.

## Download / Build

### Use a release

Download the latest zip from the [GitHub Releases page](https://github.com/Garvittt-API/Francium-browser/releases/latest),
extract it, and run `Francium.exe`. Windows 11 includes the WebView2 runtime. No installer is needed.

### Build from source

Requires Windows 11 and Rust 1.85 or newer (the project uses Rust edition 2024).

```powershell
git clone https://github.com/Garvittt-API/Francium-browser.git
cd Francium-browser
.\build.ps1
```

The build produces `Francium.exe` in the repository root. Run `cargo test` and
`cargo fmt --check` to verify the source.

## Architecture

Francium uses Rust with tao for its native Windows window and wry for WebView2. WebView2 is
Microsoft's Chromium-based rendering runtime and is pre-installed on Windows 11. Each live tab
uses its own WebView2; hibernated tabs recreate their view when selected.

The fixed 72-pixel toolbar and New Tab interface are HTML, CSS, and JavaScript embedded with
`include_str!`. Lightweight sidebar, settings, split, reader, bookmark, history, and workspace
interfaces run inside the existing toolbar or active content WebView2. Rust and the UI communicate
through wry's IPC handler for tabs, address-bar navigation, shield statistics, and local data.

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

- Chromium extensions are not supported; WebView2 does not expose Chrome extension APIs.
- Widevine is not bundled. DRM playback depends on the installed WebView2 runtime.
- Passkeys and WebAuthn depend on the installed WebView2 runtime and Windows.
- Ad and tracker blocking is best-effort JavaScript and DOM handling, not a native network filter;
  some requests may bypass it.
- Fingerprint noise covers selected APIs only and does not spoof the User-Agent or timezone.
- Tab hibernation reloads the URL on wake, losing page state and that WebView's in-page history.
- Split view requires two tabs in the same workspace and does not create a separate WebView process.
- Reader mode is a local DOM transformation and may not extract every article layout.
- Francium has no password manager or sync service.

## Credits

- [Helium](https://github.com/imputnet/helium) for UI inspiration and feature research.
- The [wry](https://github.com/tauri-apps/wry) and [tao](https://github.com/tauri-apps/tao) crates.
- Microsoft WebView2.

Francium is an independent project and does not include Helium or Chromium source.

## License

Francium is licensed under the MIT license; see [LICENSE](LICENSE). WebView2 is Microsoft's
runtime; see [NOTICE](NOTICE).

Built by Francium contributors.
