use serde_json::Value;
use tao::window::Window;
use wry::{
    Rect,
    dpi::{LogicalSize, PhysicalPosition, PhysicalSize},
};

/// The icon rail on the left.
pub const RAIL_WIDTH: f64 = 58.0;
/// The tab column that `vertical_tabs` pins beside the rail.
pub const PINNED_WIDTH: f64 = 260.0;
/// Space between the page and the rail or window edge.
pub const FRAME_GAP: f64 = 8.0;
/// The strip across the top that holds the window buttons. No page reaches it.
pub const TOP_STRIP_HEIGHT: f64 = 38.0;
/// Corner radius of the page.
pub const FRAME_RADIUS: f64 = 14.0;
pub const FIND_HEIGHT: f64 = 44.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ContentBounds {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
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
        let split = (self.width * ratio)
            .round()
            .clamp(1.0, (self.width - 1.0).max(1.0));
        let (x, width) = if left {
            (self.x, split - FRAME_GAP / 2.0)
        } else {
            (
                self.x + split + FRAME_GAP / 2.0,
                self.width - split - FRAME_GAP / 2.0,
            )
        };
        ViewBounds {
            x,
            y: self.y,
            width: width.max(1.0),
            height: self.height,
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
    /// Physical pixel rectangle at the given DPI scale, rounded the way wry
    /// rounds positions and sizes.
    pub fn physical(self, scale: f64) -> (i32, i32, i32, i32) {
        let pixels = |value: f64| (value * scale).round() as i32;
        (
            pixels(self.x),
            pixels(self.y),
            pixels(self.width),
            pixels(self.height),
        )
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
const LOGO_MARK: &[u8] = include_bytes!("../ui/logo-mark.png");
const LOGO_MARK_DARK: &[u8] = include_bytes!("../ui/logo-mark-dark.png");

pub fn toolbar_html() -> String {
    TOOLBAR_TEMPLATE
        .replace("/* __FRANCIUM_CSS__ */", TOOLBAR_STYLES)
        .replace("/* __FRANCIUM_TOOLBAR_JS__ */", TOOLBAR_SCRIPT)
        .replace("/* __FRANCIUM_OVERLAY_JS__ */", OVERLAY_SCRIPT)
        .replace("__FRANCIUM_LOGO_MARK__", &png_data_uri(LOGO_MARK))
        .replace("__FRANCIUM_LOGO_MARK_DARK__", &png_data_uri(LOGO_MARK_DARK))
}

/// The shell is loaded from a string, so it cannot refer to files.
fn png_data_uri(bytes: &[u8]) -> String {
    const DIGITS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut uri = String::from("data:image/png;base64,");
    for chunk in bytes.chunks(3) {
        let mut group = [0_u8; 4];
        group[1..=chunk.len()].copy_from_slice(chunk);
        let value = u32::from_be_bytes(group);
        for index in 0..4 {
            uri.push(if index <= chunk.len() {
                char::from(DIGITS[(value >> (18 - 6 * index)) as usize & 63])
            } else {
                '='
            });
        }
    }
    uri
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

/// The region left for web pages once the rail and gaps are subtracted.
/// Overlays do not change it: they are stacked above the pages instead.
pub fn content_bounds(width: f64, height: f64, pinned: bool, find_open: bool) -> ContentBounds {
    let x = chrome_width(pinned) + FRAME_GAP;
    let top = TOP_STRIP_HEIGHT + FRAME_GAP;
    let y = if find_open {
        top + FIND_HEIGHT + FRAME_GAP
    } else {
        top
    };
    ContentBounds {
        x,
        y,
        width: (width.round() - x - FRAME_GAP).max(0.0),
        height: (height.round() - y - FRAME_GAP).max(0.0),
    }
}

pub fn chrome_width(pinned: bool) -> f64 {
    RAIL_WIDTH + if pinned { PINNED_WIDTH } else { 0.0 }
}

/// The single shell WebView always fills the client area; a window region
/// decides which parts of it are there. Physical pixels, so that no rounding
/// leaves a gap at the right or bottom edge.
pub fn shell_bounds((width, height): (u32, u32)) -> Rect {
    Rect {
        position: PhysicalPosition::new(0, 0).into(),
        size: PhysicalSize::new(width, height).into(),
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
        // The base64 of the embedded logo may spell anything.
        let markup = toolbar_html()
            .replace(&png_data_uri(LOGO_MARK), "")
            .replace(&png_data_uri(LOGO_MARK_DARK), "");
        assert!(!markup.contains("ntp"));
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
    fn the_rail_embeds_both_logo_marks() {
        let prefix = "data:image/png;base64,";
        assert_eq!(png_data_uri(b"Man"), format!("{prefix}TWFu"));
        assert_eq!(png_data_uri(b"Ma"), format!("{prefix}TWE="));
        assert_eq!(png_data_uri(b"M"), format!("{prefix}TQ=="));
        let html = toolbar_html();
        assert!(html.contains(&png_data_uri(LOGO_MARK)));
        assert!(html.contains(&png_data_uri(LOGO_MARK_DARK)));
    }

    #[test]
    fn the_page_is_inset_from_the_rail_and_every_edge() {
        let page = content_bounds(1200.0, 800.0, false, false).view_bounds();
        assert_eq!(page.physical(1.0), (66, 46, 1126, 746));
        assert_eq!(page.physical(1.5), (99, 69, 1689, 1119));
        let finding = content_bounds(1200.0, 800.0, false, true).view_bounds();
        assert_eq!(finding.physical(1.0), (66, 98, 1126, 694));
        let pinned = content_bounds(1200.0, 800.0, true, false).view_bounds();
        assert_eq!(pinned.physical(1.0), (326, 46, 866, 746));
        // Smaller than the chrome: never negative.
        let tiny = content_bounds(40.0, 4.0, false, false).view_bounds();
        assert_eq!((tiny.width, tiny.height), (0.0, 0.0));
    }

    #[test]
    fn split_views_share_the_page_area_with_a_gap() {
        let content = content_bounds(1200.0, 800.0, false, false);
        let left = content.split_bounds(0.5, true);
        let right = content.split_bounds(0.5, false);
        assert_eq!((left.x, left.width), (66.0, 559.0));
        assert_eq!((right.x, right.width), (633.0, 559.0));
    }
}
