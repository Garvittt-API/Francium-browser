use serde_json::Value;
use tao::window::Window;
use wry::{Rect, dpi::LogicalSize};

pub const TOOLBAR_HEIGHT: f64 = 72.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ContentBounds {
    width: f64,
    height: f64,
}

#[test]
fn toolbar_bounds_switch_between_normal_and_full_overlay() {
    let normal = toolbar_bounds(1200.0, 800.0, false);
    let overlay = toolbar_bounds(1200.0, 800.0, true);
    assert_eq!(
        normal,
        ViewBounds {
            x: 0.0,
            y: 0.0,
            width: 1200.0,
            height: 72.0
        }
    );
    assert_eq!(
        overlay,
        ViewBounds {
            x: 0.0,
            y: 0.0,
            width: 1200.0,
            height: 800.0
        }
    );
}

impl ContentBounds {
    pub fn view_bounds(self) -> ViewBounds {
        ViewBounds {
            x: 0.0,
            y: TOOLBAR_HEIGHT,
            width: self.width,
            height: self.height,
        }
    }

    pub fn split_bounds(self, ratio: f64, left: bool) -> ViewBounds {
        let left_width = (self.width * ratio)
            .round()
            .clamp(1.0, (self.width - 1.0).max(1.0));
        if left {
            ViewBounds {
                x: 0.0,
                y: TOOLBAR_HEIGHT,
                width: left_width,
                height: self.height,
            }
        } else {
            ViewBounds {
                x: left_width,
                y: TOOLBAR_HEIGHT,
                width: (self.width - left_width).max(1.0),
                height: self.height,
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewBounds {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

impl ViewBounds {
    pub fn rect(self) -> Rect {
        Rect {
            position: tao::dpi::LogicalPosition::new(self.x, self.y).into(),
            size: LogicalSize::new(self.width, self.height).into(),
        }
    }
}

const TOOLBAR_TEMPLATE: &str = include_str!("../ui/toolbar.html");
const TOOLBAR_STYLES: &str = include_str!("../ui/styles.css");
const TOOLBAR_SCRIPT: &str = include_str!("../ui/toolbar.js");
const NEWTAB_TEMPLATE: &str = include_str!("../ui/newtab.html");
const BROWSER_OVERLAY_SCRIPT: &str = include_str!("../ui/browser-overlay.js");
const READER_SCRIPT: &str = include_str!("../ui/reader.js");
const NAVIGATION_SCRIPT: &str = include_str!("../ui/navigation.js");
const NEWTAB_LOGO_DATA_URI: &str = include_str!("../ui/logo-data-uri.txt");

pub fn toolbar_html() -> String {
    TOOLBAR_TEMPLATE
        .replace("/* __TOOLBAR_STYLES__ */", TOOLBAR_STYLES)
        .replace("// __BROWSER_OVERLAY_SCRIPT__", BROWSER_OVERLAY_SCRIPT)
        .replace("// __TOOLBAR_SCRIPT__", TOOLBAR_SCRIPT)
}

pub fn newtab_html() -> String {
    NEWTAB_TEMPLATE.replace("__LOGO_DATA_URI__", NEWTAB_LOGO_DATA_URI.trim())
}

pub fn reader_script() -> &'static str {
    READER_SCRIPT
}

pub fn navigation_script() -> &'static str {
    NAVIGATION_SCRIPT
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

pub fn logical_height(window: &Window) -> f64 {
    window
        .inner_size()
        .to_logical::<f64>(window.scale_factor())
        .height
        .round()
}

pub fn toolbar_bounds(width: f64, height: f64, overlay_open: bool) -> ViewBounds {
    ViewBounds {
        x: 0.0,
        y: 0.0,
        width,
        height: if overlay_open { height } else { TOOLBAR_HEIGHT },
    }
}

pub fn shell_bounds(window: &Window, overlay_open: bool) -> Rect {
    toolbar_bounds(logical_width(window), logical_height(window), overlay_open).rect()
}

pub fn find_bounds(window: &Window) -> Rect {
    Rect {
        position: tao::dpi::LogicalPosition::new(0.0, 0.0).into(),
        size: LogicalSize::new(logical_width(window), TOOLBAR_HEIGHT + 44.0).into(),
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
        assert!(toolbar_html().contains("strict_https"));
    }

    #[test]
    fn content_bounds_round_logical_window_size_before_subtracting_toolbar() {
        let bounds = content_bounds(1200.4, 800.6);
        assert_eq!(bounds.width, 1200.0);
        assert_eq!(bounds.height, 729.0);
    }

    #[test]
    fn split_bounds_cover_the_content_area_without_gaps() {
        let bounds = content_bounds(1200.0, 800.0);
        let left = bounds.split_bounds(0.4, true);
        let right = bounds.split_bounds(0.4, false);
        assert_eq!(
            left,
            ViewBounds {
                x: 0.0,
                y: 72.0,
                width: 480.0,
                height: 728.0
            }
        );
        assert_eq!(
            right,
            ViewBounds {
                x: 480.0,
                y: 72.0,
                width: 720.0,
                height: 728.0
            }
        );
        assert_eq!(left.width + right.width, bounds.width);
    }
}
