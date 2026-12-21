use serde_json::Value;
use tao::window::Window;
use wry::{Rect, dpi::LogicalSize};

pub const TOOLBAR_HEIGHT: f64 = 72.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ContentBounds {
    width: f64,
    height: f64,
}

impl ContentBounds {
    pub fn rect(self) -> Rect {
        Rect {
            position: tao::dpi::LogicalPosition::new(0.0, TOOLBAR_HEIGHT).into(),
            size: LogicalSize::new(self.width, self.height).into(),
        }
    }
}

const TOOLBAR_TEMPLATE: &str = include_str!("../ui/toolbar.html");
const TOOLBAR_STYLES: &str = include_str!("../ui/styles.css");
const TOOLBAR_SCRIPT: &str = include_str!("../ui/toolbar.js");
const NEWTAB_TEMPLATE: &str = include_str!("../ui/newtab.html");
const SETTINGS_TEMPLATE: &str = include_str!("../ui/settings.html");
const NEWTAB_LOGO_DATA_URI: &str = include_str!("../ui/logo-data-uri.txt");

pub fn toolbar_html() -> String {
    TOOLBAR_TEMPLATE
        .replace("/* __TOOLBAR_STYLES__ */", TOOLBAR_STYLES)
        .replace("// __TOOLBAR_SCRIPT__", TOOLBAR_SCRIPT)
}

pub fn newtab_html() -> String {
    NEWTAB_TEMPLATE.replace("__LOGO_DATA_URI__", NEWTAB_LOGO_DATA_URI.trim())
}

pub fn settings_html() -> &'static str {
    SETTINGS_TEMPLATE
}

pub fn newtab_favicon() -> &'static str {
    NEWTAB_LOGO_DATA_URI.trim()
}

pub fn bounds(window: &Window) -> ContentBounds {
    let size = window.inner_size().to_logical::<f64>(window.scale_factor());
    content_bounds(size.width, size.height)
}

fn content_bounds(width: f64, height: f64) -> ContentBounds {
    ContentBounds {
        width: width.round(),
        height: (height.round() - TOOLBAR_HEIGHT).max(0.0),
    }
}

pub fn logical_width(window: &Window) -> f64 {
    window
        .inner_size()
        .to_logical::<f64>(window.scale_factor())
        .width
        .round()
}

pub fn shell_bounds(window: &Window) -> Rect {
    Rect {
        position: tao::dpi::LogicalPosition::new(0.0, 0.0).into(),
        size: LogicalSize::new(logical_width(window), TOOLBAR_HEIGHT).into(),
    }
}

pub fn settings_bounds(window: &Window) -> Rect {
    let size = window.inner_size().to_logical::<f64>(window.scale_factor());
    let content_height = (size.height - TOOLBAR_HEIGHT).max(0.0);
    let width = (size.width - 32.0).clamp(0.0, 480.0);
    let height = (content_height - 32.0).clamp(0.0, 480.0);
    Rect {
        position: tao::dpi::LogicalPosition::new(
            (size.width - width) / 2.0,
            TOOLBAR_HEIGHT + (content_height - height) / 2.0,
        )
        .into(),
        size: LogicalSize::new(width, height).into(),
    }
}

pub fn command(raw: &str) -> Option<Value> {
    serde_json::from_str(raw).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ipc_commands_parse_as_json() {
        let parsed = command(r#"{"cmd":"navigate","value":"https://example.test"}"#).unwrap();
        assert_eq!(parsed["cmd"], "navigate");
        assert_eq!(parsed["value"], "https://example.test");
    }

    #[test]
    fn extracted_ui_assets_are_available() {
        assert!(toolbar_html().contains("--francium-accent"));
        let newtab = newtab_html();
        assert!(newtab.contains("Francium"));
        assert!(newtab.contains("data:image/png;base64,"));
        assert!(!newtab.contains("__LOGO_DATA_URI__"));
        assert!(!toolbar_html().contains("ntp"));
        assert!(settings_html().contains("strict_https"));
    }

    #[test]
    fn content_bounds_round_logical_window_size_before_subtracting_toolbar() {
        let bounds = content_bounds(1200.4, 800.6);
        assert_eq!(bounds.width, 1200.0);
        assert_eq!(bounds.height, 729.0);
    }
}
