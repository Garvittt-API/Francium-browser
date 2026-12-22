//! Frameless window chrome on Windows.
//!
//! tao removes the title bar; this module owns everything that goes with it:
//! the client area, the resize edges, maximising to the work area, DWM rounded
//! corners, the colours painted around the WebViews, and the window regions
//! that round the pages.
//!
//! WebView2 draws into windows owned by another process, so they cannot be
//! subclassed to pass hit tests through. Instead no WebView covers the outer
//! `RESIZE_BORDER` pixels, and the main window hit-tests that strip itself.

use std::cell::RefCell;

use tao::platform::windows::WindowExtWindows;
use tao::window::Window;

use crate::ui::{FIND_HEIGHT, FRAME_GAP, TOP_STRIP_HEIGHT};
use wry::{WebView, WebViewExtWindows};

/// Width of the resize zone along each edge, in logical pixels.
pub const RESIZE_BORDER: f64 = 6.0;


const WM_GETMINMAXINFO: u32 = 0x0024;
const WM_ERASEBKGND: u32 = 0x0014;
const WM_NCCALCSIZE: u32 = 0x0083;
const WM_NCHITTEST: u32 = 0x0084;
const WM_NCACTIVATE: u32 = 0x0086;
const WM_SYSCOMMAND: u32 = 0x0112;
const WM_XBUTTONDOWN: u32 = 0x020b;
const SC_KEYMENU: usize = 0xf100;

const HTLEFT: isize = 10;
const HTRIGHT: isize = 11;
const HTTOP: isize = 12;
const HTTOPLEFT: isize = 13;
const HTTOPRIGHT: isize = 14;
const HTBOTTOM: isize = 15;
const HTBOTTOMLEFT: isize = 16;
const HTBOTTOMRIGHT: isize = 17;

const SWP_NOSIZE: u32 = 0x0001;
const SWP_NOMOVE: u32 = 0x0002;
const SWP_NOZORDER: u32 = 0x0004;
const SWP_NOACTIVATE: u32 = 0x0010;
const SWP_FRAMECHANGED: u32 = 0x0020;
const SWP_SHOWWINDOW: u32 = 0x0040;
const HWND_TOP: isize = 0;

const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
const DWMWCP_ROUND: i32 = 2;

const MONITOR_DEFAULTTONEAREST: u32 = 2;
const PS_SOLID: i32 = 0;
const NULL_BRUSH: i32 = 5;
const RGN_OR: i32 = 2;
const SUBCLASS_ID: usize = 0x4652_414e;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Point {
    x: i32,
    y: i32,
}

#[repr(C)]
struct MinMaxInfo {
    reserved: Point,
    max_size: Point,
    max_position: Point,
    min_track_size: Point,
    max_track_size: Point,
}

#[repr(C)]
#[derive(Default)]
struct MonitorInfo {
    size: u32,
    monitor: Rect,
    work: Rect,
    flags: u32,
}

type SubclassProc = unsafe extern "system" fn(isize, u32, usize, isize, usize, usize) -> isize;

#[link(name = "comctl32")]
unsafe extern "system" {
    fn SetWindowSubclass(hwnd: isize, proc: SubclassProc, id: usize, data: usize) -> i32;
    fn DefSubclassProc(hwnd: isize, message: u32, wparam: usize, lparam: isize) -> isize;
}

#[link(name = "dwmapi")]
unsafe extern "system" {
    fn DwmSetWindowAttribute(hwnd: isize, attribute: u32, value: *const i32, size: u32) -> i32;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn SetWindowPos(
        hwnd: isize,
        insert_after: isize,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        flags: u32,
    ) -> i32;
    fn SetWindowRgn(hwnd: isize, region: isize, redraw: i32) -> i32;
    fn GetWindowRect(hwnd: isize, rect: *mut Rect) -> i32;
    fn GetClientRect(hwnd: isize, rect: *mut Rect) -> i32;
    fn GetDpiForWindow(hwnd: isize) -> u32;
    fn IsZoomed(hwnd: isize) -> i32;
    fn MonitorFromWindow(hwnd: isize, flags: u32) -> isize;
    fn GetMonitorInfoW(monitor: isize, info: *mut MonitorInfo) -> i32;
    fn InvalidateRect(hwnd: isize, rect: *const Rect, erase: i32) -> i32;
    fn FillRect(dc: isize, rect: *const Rect, brush: isize) -> i32;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateRectRgn(left: i32, top: i32, right: i32, bottom: i32) -> isize;
    fn CreateRoundRectRgn(
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
        ellipse_width: i32,
        ellipse_height: i32,
    ) -> isize;
    fn CombineRgn(destination: isize, first: isize, second: isize, mode: i32) -> i32;
    fn CreateSolidBrush(color: u32) -> isize;
    fn CreatePen(style: i32, width: i32, color: u32) -> isize;
    fn GetStockObject(object: i32) -> isize;
    fn SelectObject(dc: isize, object: isize) -> isize;
    fn RoundRect(
        dc: isize,
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
        width: i32,
        height: i32,
    ) -> i32;
    fn DeleteObject(object: isize) -> i32;
}

/// What the main window paints in the space the WebViews leave free.
/// Sizes are physical pixels.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Frame {
    pub dark: bool,
    pub rail_width: i32,
    pub corner_diameter: i32,
    pub pages: Vec<Rect>,
}

thread_local! {
    // The window procedure runs on the UI thread, the only writer.
    static FRAME: RefCell<Frame> = RefCell::new(Frame::default());
    static SIDE_BUTTON: RefCell<Option<Box<dyn Fn(&'static str)>>> = RefCell::new(None);
}

/// COLORREF is `0x00BBGGRR`.
const fn rgb(red: u8, green: u8, blue: u8) -> u32 {
    red as u32 | (green as u32) << 8 | (blue as u32) << 16
}

/// Outer background, rail and page outline.
fn palette(dark: bool) -> (u32, u32, u32) {
    if dark {
        (
            rgb(0x08, 0x09, 0x0b),
            rgb(0x0b, 0x0c, 0x0e),
            rgb(0x26, 0x28, 0x2f),
        )
    } else {
        (
            rgb(0xf3, 0xf4, 0xf6),
            rgb(0xff, 0xff, 0xff),
            rgb(0xd8, 0xdb, 0xe2),
        )
    }
}

/// Which resize zone the screen point is in, if any.
pub fn hit_test(window: Rect, x: i32, y: i32, border: i32) -> Option<isize> {
    if x < window.left || x >= window.right || y < window.top || y >= window.bottom {
        return None;
    }
    let left = x < window.left + border;
    let right = x >= window.right - border;
    let top = y < window.top + border;
    let bottom = y >= window.bottom - border;
    Some(match (left, right, top, bottom) {
        (true, _, true, _) => HTTOPLEFT,
        (_, true, true, _) => HTTOPRIGHT,
        (true, _, _, true) => HTBOTTOMLEFT,
        (_, true, _, true) => HTBOTTOMRIGHT,
        (true, ..) => HTLEFT,
        (_, true, ..) => HTRIGHT,
        (_, _, true, _) => HTTOP,
        (_, _, _, true) => HTBOTTOM,
        _ => return None,
    })
}

/// The mouse's back and forward buttons, from a `WM_XBUTTONDOWN` parameter.
pub fn side_button_command(wparam: usize) -> Option<&'static str> {
    match (wparam >> 16) & 0xffff {
        1 => Some("back"),
        2 => Some("forward"),
        _ => None,
    }
}

/// Alt or F10 on their own. Alt+Space carries the space and keeps working.
pub fn is_bare_menu_key(wparam: usize, lparam: isize) -> bool {
    wparam & 0xfff0 == SC_KEYMENU && lparam == 0
}

/// A maximised frameless window must stay inside the monitor work area, or it
/// covers the taskbar and hangs over the screen edges.
pub fn clamp_to_work_area(proposed: Rect, work: Rect) -> Rect {
    Rect {
        left: proposed.left.max(work.left),
        top: proposed.top.max(work.top),
        right: proposed.right.min(work.right),
        bottom: proposed.bottom.min(work.bottom),
    }
}

fn monitor_info(hwnd: isize) -> Option<MonitorInfo> {
    let mut info = MonitorInfo {
        size: size_of::<MonitorInfo>() as u32,
        ..MonitorInfo::default()
    };
    let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
    (unsafe { GetMonitorInfoW(monitor, &mut info) } != 0).then_some(info)
}

unsafe fn paint(hwnd: isize, dc: isize) {
    let mut client = Rect::default();
    unsafe { GetClientRect(hwnd, &mut client) };
    FRAME.with_borrow(|frame| unsafe {
        let (outer, rail, outline) = palette(frame.dark);
        for (area, color) in [
            (client, outer),
            (
                Rect {
                    right: frame.rail_width,
                    ..client
                },
                rail,
            ),
        ] {
            let brush = CreateSolidBrush(color);
            FillRect(dc, &area, brush);
            DeleteObject(brush);
        }
        // A one pixel rounded outline just outside each page.
        let pen = CreatePen(PS_SOLID, 1, outline);
        let old_pen = SelectObject(dc, pen);
        let old_brush = SelectObject(dc, GetStockObject(NULL_BRUSH));
        for page in &frame.pages {
            RoundRect(
                dc,
                page.left - 1,
                page.top - 1,
                page.right + 1,
                page.bottom + 1,
                frame.corner_diameter + 2,
                frame.corner_diameter + 2,
            );
        }
        SelectObject(dc, old_brush);
        SelectObject(dc, old_pen);
        DeleteObject(pen);
    });
}

unsafe extern "system" fn window_proc(
    hwnd: isize,
    message: u32,
    wparam: usize,
    lparam: isize,
    _id: usize,
    _data: usize,
) -> isize {
    unsafe {
        match message {
            WM_NCCALCSIZE if wparam != 0 => {
                // Returning zero makes the whole window client area.
                if IsZoomed(hwnd) != 0
                    && let Some(info) = monitor_info(hwnd)
                {
                    // The first member of NCCALCSIZE_PARAMS is the proposed rectangle.
                    let proposed = lparam as *mut Rect;
                    *proposed = clamp_to_work_area(*proposed, info.work);
                }
                0
            }
            WM_NCHITTEST if IsZoomed(hwnd) == 0 => {
                let mut window = Rect::default();
                GetWindowRect(hwnd, &mut window);
                // Signed screen coordinates: monitors can sit left of or above zero.
                let x = i32::from(lparam as u32 as u16 as i16);
                let y = i32::from((lparam as u32 >> 16) as u16 as i16);
                let border =
                    (RESIZE_BORDER * f64::from(GetDpiForWindow(hwnd)) / 96.0).round() as i32;
                hit_test(window, x, y, border)
                    .unwrap_or_else(|| DefSubclassProc(hwnd, message, wparam, lparam))
            }
            WM_GETMINMAXINFO => {
                // tao applies the minimum size first.
                let result = DefSubclassProc(hwnd, message, wparam, lparam);
                if let Some(info) = monitor_info(hwnd) {
                    let limits = &mut *(lparam as *mut MinMaxInfo);
                    limits.max_position = Point {
                        x: info.work.left - info.monitor.left,
                        y: info.work.top - info.monitor.top,
                    };
                    limits.max_size = Point {
                        x: info.work.right - info.work.left,
                        y: info.work.bottom - info.work.top,
                    };
                }
                result
            }
            // Over the frame only: WebView2 handles these buttons on pages.
            WM_XBUTTONDOWN => match side_button_command(wparam) {
                Some(command) => {
                    SIDE_BUTTON.with_borrow(|send| {
                        if let Some(send) = send {
                            send(command);
                        }
                    });
                    1
                }
                None => DefSubclassProc(hwnd, message, wparam, lparam),
            },
            // Releasing Alt would enter the menu loop of a menu that does not
            // exist, freezing input until another key arrives.
            WM_SYSCOMMAND if is_bare_menu_key(wparam, lparam) => 0,
            // -1 stops the default handler painting a caption on activation.
            WM_NCACTIVATE => DefSubclassProc(hwnd, message, wparam, -1),
            WM_ERASEBKGND => {
                paint(hwnd, wparam as isize);
                1
            }
            _ => DefSubclassProc(hwnd, message, wparam, lparam),
        }
    }
}

fn set_dwm_attribute(hwnd: isize, attribute: u32, value: i32) -> i32 {
    unsafe { DwmSetWindowAttribute(hwnd, attribute, &value, size_of::<i32>() as u32) }
}

fn set_dark_attribute(hwnd: isize, dark: bool) -> i32 {
    set_dwm_attribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, i32::from(dark))
}

/// Takes over the frame of an undecorated window. Returns a line for `ui.log`
/// with the DWM results; older Windows versions reject the corner preference.
pub fn install(
    window: &Window,
    dark: bool,
    on_side_button: impl Fn(&'static str) + 'static,
) -> Result<String, String> {
    let hwnd = window.hwnd();
    SIDE_BUTTON.set(Some(Box::new(on_side_button)));
    if unsafe { SetWindowSubclass(hwnd, window_proc, SUBCLASS_ID, 0) } == 0 {
        return Err("Cannot take over the window frame.".to_string());
    }
    let corner = set_dwm_attribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND);
    let theme = set_dark_attribute(hwnd, dark);
    let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED;
    // Makes Windows send WM_NCCALCSIZE again, now to the subclass.
    unsafe { SetWindowPos(hwnd, HWND_TOP, 0, 0, 0, 0, flags) };
    Ok(format!(
        "chrome:dwm-corner=0x{:08x} dwm-dark=0x{:08x}",
        corner as u32, theme as u32
    ))
}

/// Repaints the frame when it has changed.
pub fn set_frame(window: &Window, frame: Frame) {
    let hwnd = window.hwnd();
    let changed = FRAME.with_borrow_mut(|current| {
        if *current == frame {
            return false;
        }
        if current.dark != frame.dark {
            set_dark_attribute(hwnd, frame.dark);
        }
        *current = frame;
        true
    });
    if changed {
        unsafe { InvalidateRect(hwnd, std::ptr::null(), 1) };
    }
}

/// The parts of the full-window shell that paint and take clicks while no
/// overlay is open: the rail (with the pinned tab column), the top strip and,
/// while finding, the find bar. Everything else belongs to the pages and the
/// main window underneath. Sizes in and out are physical pixels, except
/// `chrome_width`.
pub fn shell_areas(
    (width, height): (i32, i32),
    scale: f64,
    chrome_width: f64,
    find_open: bool,
    maximized: bool,
) -> Vec<Rect> {
    let px = |value: f64| (value * scale).round() as i32;
    // The resize strip stays with the main window; maximised has none.
    let edge = if maximized { 0 } else { px(RESIZE_BORDER) };
    let mut areas = vec![
        Rect {
            left: edge,
            top: edge,
            right: px(chrome_width),
            bottom: height - edge,
        },
        Rect {
            left: edge,
            top: edge,
            right: width - edge,
            bottom: px(TOP_STRIP_HEIGHT),
        },
    ];
    if find_open {
        // Matches `#findbar` in the stylesheet.
        let top = TOP_STRIP_HEIGHT + FRAME_GAP;
        areas.push(Rect {
            left: px(chrome_width + FRAME_GAP),
            top: px(top),
            right: width - px(FRAME_GAP),
            bottom: px(top + FIND_HEIGHT),
        });
    }
    areas
}

/// The shape of a page window, relative to its own top left corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Region {
    pub hwnd: isize,
    pub area: Rect,
    pub diameter: i32,
}

/// Rounds the corners of a page window.
pub fn set_region(webview: &WebView, region: Region) -> Result<(), String> {
    let Region { area, diameter, .. } = region;
    // The right and bottom edges of a GDI region are exclusive.
    let handle = unsafe {
        CreateRoundRectRgn(
            area.left,
            area.top,
            area.right + 1,
            area.bottom + 1,
            diameter,
            diameter,
        )
    };
    if handle == 0 {
        return Err("Cannot create a window region.".to_string());
    }
    assign_region(webview, handle)
}

/// Clips the shell to the union of `areas`, or to its full rectangle for `None`.
pub fn set_shell_region(shell: &WebView, areas: Option<&[Rect]>) -> Result<(), String> {
    let Some(areas) = areas else {
        return assign_region(shell, 0);
    };
    let union = unsafe { CreateRectRgn(0, 0, 0, 0) };
    if union == 0 {
        return Err("Cannot create a window region.".to_string());
    }
    for area in areas {
        unsafe {
            let part = CreateRectRgn(area.left, area.top, area.right, area.bottom);
            let combined = part != 0 && CombineRgn(union, union, part, RGN_OR) != 0;
            DeleteObject(part);
            if !combined {
                DeleteObject(union);
                return Err("Cannot combine window regions.".to_string());
            }
        }
    }
    assign_region(shell, union)
}

fn assign_region(webview: &WebView, handle: isize) -> Result<(), String> {
    // On success the window owns the region; otherwise it is still ours to free.
    if unsafe { SetWindowRgn(handle_of(webview), handle, 1) } == 0 {
        if handle != 0 {
            unsafe { DeleteObject(handle) };
        }
        return Err("Cannot shape a WebView.".to_string());
    }
    Ok(())
}

pub fn handle_of(webview: &WebView) -> isize {
    webview.hwnd().0 as isize
}

/// Keeps the shell above the pages, which wry creates at the top of the stack.
pub fn raise(shell: &WebView) -> Result<(), String> {
    let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW;
    if unsafe { SetWindowPos(handle_of(shell), HWND_TOP, 0, 0, 0, 0, flags) } == 0 {
        return Err("Cannot change the toolbar WebView Z-order.".to_string());
    }
    Ok(())
}

/// The DPI scale of the monitor the window is on.
pub fn scale_of(window: &Window) -> f64 {
    f64::from(unsafe { GetDpiForWindow(window.hwnd()) }) / 96.0
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: Rect = Rect {
        left: -100,
        top: 50,
        right: 700,
        bottom: 650,
    };

    #[test]
    fn all_eight_resize_zones_are_hit_and_the_interior_is_not() {
        let cases = [
            ((-100, 300), Some(HTLEFT)),
            ((699, 300), Some(HTRIGHT)),
            ((300, 50), Some(HTTOP)),
            ((300, 649), Some(HTBOTTOM)),
            ((-98, 52), Some(HTTOPLEFT)),
            ((697, 52), Some(HTTOPRIGHT)),
            ((-98, 647), Some(HTBOTTOMLEFT)),
            ((697, 647), Some(HTBOTTOMRIGHT)),
            ((-94, 300), None),
            ((693, 300), None),
            ((300, 56), None),
            ((700, 300), None),
        ];
        for ((x, y), expected) in cases {
            assert_eq!(hit_test(WINDOW, x, y, 6), expected, "{x},{y}");
        }
    }

    #[test]
    fn mouse_side_buttons_navigate_history() {
        assert_eq!(side_button_command(1 << 16), Some("back"));
        assert_eq!(side_button_command((2 << 16) | 0x40), Some("forward"));
        assert_eq!(side_button_command(0), None);
    }

    #[test]
    fn only_a_bare_menu_key_is_swallowed() {
        assert!(is_bare_menu_key(SC_KEYMENU, 0));
        assert!(!is_bare_menu_key(SC_KEYMENU, b' ' as isize));
        assert!(!is_bare_menu_key(0xf060, 0));
    }

    #[test]
    fn maximised_windows_stay_inside_the_work_area() {
        let proposed = Rect {
            left: -8,
            top: -8,
            right: 1928,
            bottom: 1088,
        };
        let work = Rect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        };
        assert_eq!(clamp_to_work_area(proposed, work), work);
    }

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
        Rect {
            left,
            top,
            right,
            bottom,
        }
    }

    #[test]
    fn the_shell_covers_only_the_rail_and_the_top_strip() {
        assert_eq!(
            shell_areas((1200, 800), 1.0, 58.0, false, false),
            [rect(6, 6, 58, 794), rect(6, 6, 1194, 38)]
        );
        assert_eq!(
            shell_areas((1920, 1040), 1.0, 58.0, false, true),
            [rect(0, 0, 58, 1040), rect(0, 0, 1920, 38)]
        );
    }

    #[test]
    fn shell_areas_scale_with_dpi_and_include_the_find_bar() {
        assert_eq!(
            shell_areas((1800, 1200), 1.5, 58.0, true, false),
            [
                rect(9, 9, 87, 1191),
                rect(9, 9, 1791, 57),
                rect(99, 69, 1788, 135)
            ]
        );
    }

    #[test]
    fn frame_colours_match_the_design() {
        assert_eq!(palette(true).0, 0x000b_0908);
        assert_eq!(palette(true).1, 0x000e_0c0b);
        assert_eq!(palette(false).0, 0x00f6_f4f3);
    }
}
