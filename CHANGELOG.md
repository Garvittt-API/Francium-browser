# Changelog

All notable changes to Francium are documented in this file.

## [0.1.1] - 2026-12-22

### Added

- `vertical_tabs` setting, defaulting to `false`.
- Local UI/IPC diagnostics in `%LOCALAPPDATA%\Francium\ui.log`.
- Downloads panel with local metadata, empty state, clear, remove, and
  open-folder actions.

### Changed

- Polished the compact toolbar with 30px rounded-square controls.
- Added consistent inline SVG icons, custom CSS tooltips, and a labeled More
  menu.
- Removed giant circular hover/active rings and inconsistent icon styling.
- Routed More menu, Downloads, Sidebar, and Settings through tested Rust IPC
  commands.
- Kept the 72px toolbar architecture and toolbar-hosted overlay behavior.

### Fixed

- Fixed real-mouse clicks for Downloads, Sidebar, More, and Settings.
- Fixed toolbar WebView Z-order and overlay painting above content WebViews.
- Restored the toolbar to 72px and restored content visibility on close.
- Added local startup/error/click diagnostics for UI troubleshooting.

### Verification

- `cargo fmt --check` passed.
- `cargo test` passed: 24 tests.
- JavaScript syntax checks passed for all `ui/*.js` files.
- `.\build.ps1` passed.
- Isolated runtime smoke test passed with session/settings persistence.
