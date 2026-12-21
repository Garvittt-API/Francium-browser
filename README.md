# Francium

A minimal Windows browser built in Rust on WebView2

![Francium logo](docs/logo.png)

![Francium screenshot](docs/screenshot.png)

## Why Francium

Francium is a small, native Windows browser UI built for speed and simplicity. It uses Rust and WebView2, keeping the application lightweight while avoiding bundled services or telemetry. Its source is open and MIT licensed.

## Features

- Compact tab strip with favicons, titles, hover actions, and animated open/close behavior.
- Address bar with local `!bang` shortcuts, DuckDuckGo search, HTTPS upgrades, and optional strict HTTPS blocking.
- Back, forward, reload, home, and a focus mode (F11) that hides non-essential toolbar controls.
- Privacy settings for best-effort ad/tracker request blocking, cookie-banner hiding, and deterministic per-session fingerprint noise.
- A local shield counter and session totals for blocked requests, hidden banners, and top blocked domains.
- Background-tab hibernation (15 minutes by default); choose 5, 15, 30 minutes, or never in Settings.
- Keyboard shortcuts: Ctrl+T, Ctrl+W, Ctrl+L, Alt+Left, Alt+Right, F5, Ctrl+R, Ctrl+Tab, F11, and F12.
- Session restore for open tab URLs.
- Automatic light/dark mode based on the Windows system theme.
- Minimal local new-tab page with a DuckDuckGo search box and quick links.
- Settings are stored locally in `%LOCALAPPDATA%\Francium\settings.json`.

## Download / Build

Requires Windows 11 and Rust 1.75+.

```powershell
git clone https://github.com/Garvittt-API/Francium-browser.git
cd Francium
.\build.ps1
```

The build produces `Francium.exe` in the repository root.

## Architecture

Francium uses Rust with tao for the native window and wry for WebView2. Microsoft Edge WebView2 is the Chromium-based rendering runtime pre-installed on Windows 11. The toolbar, settings, privacy initialization script, and new-tab UI are embedded into the executable from `ui\` via `include_str!`.

## Known limitations

- The built-in ad/tracker rules and cookie-banner selectors are local and intentionally small. Blocking is implemented with JavaScript wrappers and DOM hiding, not a native WebView2 network filter; static or otherwise unobserved requests may bypass it, and some sites can interfere with page-context scripts. Francium does not implement Helium's full filter lists, CNAME uncloaking, or independent third-party-cookie blocking.
- Fingerprint noise covers selected JavaScript-visible values (hardware concurrency, device memory, Canvas 2D read/export, and Web Audio analyser/oscillator paths). It does not spoof the user agent, platform, language, or timezone, and does not cover every fingerprinting surface.
- Hibernating a background tab destroys its WebView2 to release resources. Reactivating it reloads its last URL, so in-page state and that WebView's back/forward history are not preserved.
- Francium has no Chromium extension support and does not bundle Widevine; DRM playback is not guaranteed. Passkeys/WebAuthn behavior depends on the installed WebView2 runtime and Windows.
- There is no remote filter download, analytics/telemetry, or auto-updater. Privacy rules and session statistics are processed locally. Normal browsing still makes network requests to the sites the user visits.
- No password manager or sync service is included.

## License

Francium is MIT licensed. See [LICENSE](LICENSE). WebView2 is Microsoft's rendering runtime; see [NOTICE](NOTICE).

## Credits

- Helium (`imputnet/helium`) for UI inspiration and flag research.
- The wry and tao Rust crates.
- Microsoft Edge WebView2.
