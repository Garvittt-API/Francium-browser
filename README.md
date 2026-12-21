# Francium

A minimal Windows browser built in Rust on WebView2

![Francium logo](docs/logo.png)

![Francium screenshot](docs/screenshot.png)

## Why Francium

Francium is a small, native Windows browser UI built for speed and simplicity. It uses Rust and WebView2, keeping the application lightweight while avoiding bundled services or telemetry. Its source is open and MIT licensed.

## Features

- Compact tab strip with favicons, titles, hover actions, and animated open/close behavior.
- Address bar with back, forward, reload, and home controls.
- Keyboard shortcuts: Ctrl+T, Ctrl+W, Ctrl+L, Alt+Left, Alt+Right, F5, Ctrl+R, Ctrl+Tab, and F12.
- Session restore for open tab URLs.
- Automatic light/dark mode based on the Windows system theme.
- Minimal local new-tab page with a DuckDuckGo search box and quick links.

## Download / Build

Requires Windows 11 and Rust 1.75+.

```powershell
git clone https://github.com/Garvittt-API/Francium-browser.git
cd Francium
.\build.ps1
```

The build produces `Francium.exe` in the repository root.

## Architecture

Francium uses Rust with tao for the native window and wry for WebView2. Microsoft Edge WebView2 is the Chromium-based rendering runtime pre-installed on Windows 11. The toolbar and new-tab UI are HTML/CSS/JavaScript embedded into the executable from `ui\` via `include_str!`.

## Known limitations

- Extensions are not supported.
- Ad blocking is not included.
- DRM playback is not guaranteed.
- No password manager or sync service is included.

## License

Francium is MIT licensed. See [LICENSE](LICENSE). WebView2 is Microsoft's rendering runtime; see [NOTICE](NOTICE).

## Credits

- Helium (`imputnet/helium`) for UI inspiration and flag research.
- The wry and tao Rust crates.
- Microsoft Edge WebView2.
