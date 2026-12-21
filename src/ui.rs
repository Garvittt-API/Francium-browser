use serde_json::Value;
use tao::window::Window;
use wry::{Rect, dpi::LogicalSize};

pub const TOOLBAR_HEIGHT: f64 = 72.0;

const TOOLBAR_TEMPLATE: &str = include_str!("../ui/toolbar.html");
const TOOLBAR_STYLES: &str = include_str!("../ui/styles.css");
const TOOLBAR_SCRIPT: &str = include_str!("../ui/toolbar.js");
pub const NEWTAB_HTML: &str = include_str!("../ui/newtab.html");

pub fn toolbar_html() -> String {
    TOOLBAR_TEMPLATE
        .replace("/* __TOOLBAR_STYLES__ */", TOOLBAR_STYLES)
        .replace("// __TOOLBAR_SCRIPT__", TOOLBAR_SCRIPT)
}

pub fn bounds(window: &Window) -> Rect {
    let size = window.inner_size().to_logical::<f64>(window.scale_factor());
    Rect {
        position: tao::dpi::LogicalPosition::new(0.0, TOOLBAR_HEIGHT).into(),
        size: LogicalSize::new(size.width, (size.height - TOOLBAR_HEIGHT).max(0.0)).into(),
    }
}

pub fn shell_bounds(window: &Window) -> Rect {
    let size = window.inner_size().to_logical::<f64>(window.scale_factor());
    Rect {
        position: tao::dpi::LogicalPosition::new(0.0, 0.0).into(),
        size: LogicalSize::new(size.width, size.height).into(),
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
        assert!(NEWTAB_HTML.contains("Francium"));
    }
}
