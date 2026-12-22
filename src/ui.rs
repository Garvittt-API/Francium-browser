use serde_json::Value;
use tao::window::Window;
use wry::{Rect, dpi::LogicalSize};

pub const TOOLBAR_HEIGHT: f64 = 72.0;
pub const RAIL_WIDTH: f64 = 52.0;
pub const SIDEBAR_WIDTH: f64 = 296.0;
/// Slim rail: the floating address bar and the framed page are inset by this.
pub const FRAME_GAP: f64 = 8.0;
pub const RAIL_BAR_HEIGHT: f64 = 44.0;
/// Corner radius of the framed page in the slim rail layout.
pub const FRAME_RADIUS: f64 = 14.0;
pub const FIND_HEIGHT: f64 = 44.0;

/// Arrangement of the chrome that stays on screen when no overlay is open.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum LayoutMode {
    #[default]
    Topbar,
    Sidebar,
    Rail,
}

impl LayoutMode {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "topbar" => Some(Self::Topbar),
            "sidebar" => Some(Self::Sidebar),
            "rail" => Some(Self::Rail),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Topbar => "topbar",
            Self::Sidebar => "sidebar",
            Self::Rail => "rail",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ContentBounds {
    x: f64,
    y: f64,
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
            x: self.x,
            y: self.y,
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
                x: self.x,
                y: self.y,
                width: left_width,
                height: self.height,
            }
        } else {
            ViewBounds {
                x: self.x + left_width,
                y: self.y,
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
    pub fn size(self) -> (f64, f64) {
        (self.width, self.height)
    }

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
const OVERLAY_SCRIPT: &str = include_str!("../ui/browser-overlay.js");
const READER_SCRIPT: &str = include_str!("../ui/reader.js");
const NAVIGATION_SCRIPT: &str = include_str!("../ui/navigation.js");
const NEWTAB_LOGO_DATA_URI: &str = include_str!("../ui/logo-data-uri.txt");

pub fn toolbar_html() -> String {
    TOOLBAR_TEMPLATE
        .replace("/* __FRANCIUM_CSS__ */", TOOLBAR_STYLES)
        .replace("/* __FRANCIUM_TOOLBAR_JS__ */", TOOLBAR_SCRIPT)
        .replace("/* __FRANCIUM_OVERLAY_JS__ */", OVERLAY_SCRIPT)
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

pub fn bounds(window: &Window, layout: LayoutMode, find_open: bool) -> ContentBounds {
    layout_content_bounds(
        logical_width(window),
        logical_height(window),
        layout,
        find_open,
    )
}

#[cfg(test)]
fn content_bounds(width: f64, height: f64) -> ContentBounds {
    layout_content_bounds(width, height, LayoutMode::Topbar, false)
}

/// The region left for web pages once the persistent chrome is subtracted.
/// Overlays do not change it: they are stacked above the pages instead.
pub fn layout_content_bounds(
    width: f64,
    height: f64,
    layout: LayoutMode,
    find_open: bool,
) -> ContentBounds {
    let find = if find_open { FIND_HEIGHT } else { 0.0 };
    let (x, y, margin) = match layout {
        LayoutMode::Topbar => (0.0, TOOLBAR_HEIGHT + find, 0.0),
        LayoutMode::Sidebar => (SIDEBAR_WIDTH, TOOLBAR_HEIGHT + find, 0.0),
        LayoutMode::Rail => (
            RAIL_WIDTH + FRAME_GAP,
            FRAME_GAP + RAIL_BAR_HEIGHT + FRAME_GAP + find,
            FRAME_GAP,
        ),
    };
    ContentBounds {
        x,
        y,
        width: (width.round() - x - margin).max(0.0),
        height: (height.round() - y - margin).max(0.0),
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

/// Bounds of the single toolbar WebView.
///
/// An open overlay needs the whole client area. So do the docked sidebar, whose
/// chrome is L-shaped, and the slim rail, which frames the page; there the
/// toolbar WebView sits below the pages in Z-order and the pages cover
/// everything except the chrome.
pub fn layout_shell_bounds(
    width: f64,
    height: f64,
    layout: LayoutMode,
    overlay_open: bool,
    find_open: bool,
) -> ViewBounds {
    if overlay_open || layout != LayoutMode::Topbar {
        return toolbar_bounds(width, height, true);
    }
    let mut bounds = toolbar_bounds(width, height, false);
    if find_open {
        bounds.height += FIND_HEIGHT;
    }
    bounds
}

pub fn shell_bounds(
    window: &Window,
    layout: LayoutMode,
    overlay_open: bool,
    find_open: bool,
) -> ViewBounds {
    layout_shell_bounds(
        logical_width(window),
        logical_height(window),
        layout,
        overlay_open,
        find_open,
    )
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
    fn toolbar_html_injects_every_asset_and_has_no_native_tooltips() {
        let html = toolbar_html();
        assert!(!html.contains("__FRANCIUM_"));
        assert!(html.contains("showFranciumSettings"));
        assert!(html.contains("showFranciumDownloads"));
        assert!(html.contains("showFranciumSidebar"));
        assert!(html.contains("closeFranciumOverlay"));
        assert!(!html.contains(" title=\""));
        assert!(!newtab_html().contains(" title=\""));
    }

    #[test]
    fn rail_layout_frames_the_page_below_a_floating_bar() {
        let content = layout_content_bounds(1200.0, 800.0, LayoutMode::Rail, false).view_bounds();
        let shell = layout_shell_bounds(1200.0, 800.0, LayoutMode::Rail, false, false);
        assert_eq!((content.x, content.y), (60.0, 60.0));
        assert_eq!((content.width, content.height), (1132.0, 732.0));
        assert_eq!((shell.width, shell.height), (1200.0, 800.0));
        let finding = layout_content_bounds(1200.0, 800.0, LayoutMode::Rail, true).view_bounds();
        assert_eq!((finding.y, finding.height), (104.0, 688.0));
    }

    #[test]
    fn sidebar_layout_insets_content_and_covers_the_client_area() {
        let content = layout_content_bounds(1200.0, 800.0, LayoutMode::Sidebar, false);
        let shell = layout_shell_bounds(1200.0, 800.0, LayoutMode::Sidebar, false, false);
        assert_eq!(
            content.view_bounds(),
            ViewBounds {
                x: 296.0,
                y: 72.0,
                width: 904.0,
                height: 728.0
            }
        );
        assert_eq!(content.split_bounds(0.5, true).x, 296.0);
        assert_eq!(content.split_bounds(0.5, false).x, 748.0);
        assert_eq!((shell.width, shell.height), (1200.0, 800.0));
    }

    #[test]
    fn find_bar_pushes_content_down_instead_of_hiding_behind_it() {
        let content = layout_content_bounds(1200.0, 800.0, LayoutMode::Topbar, true).view_bounds();
        let shell = layout_shell_bounds(1200.0, 800.0, LayoutMode::Topbar, false, true);
        assert_eq!(content.y, 116.0);
        assert_eq!(shell.height, content.y);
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
