#![windows_subsystem = "windows"]

mod browser;
mod downloads;
mod icon;
mod native;
mod permissions;
mod shields;
mod ui;
mod window_chrome;

use std::env;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use browser::{AppEvent, Browser};
use tao::dpi::LogicalSize;
use tao::event::{ElementState, Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::keyboard::{KeyCode, ModifiersState};
use tao::platform::windows::WindowBuilderExtWindows;
use tao::window::WindowBuilder;

const MB_OK: u32 = 0;
const MB_ICONERROR: u32 = 0x10;

#[link(name = "user32")]
unsafe extern "system" {
    fn MessageBoxW(window: isize, text: *const u16, title: *const u16, kind: u32) -> i32;
}

fn main() {
    if let Err(error) = run() {
        show_error(&error);
    }
}

fn run() -> Result<(), String> {
    let app_data = env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .ok_or_else(|| "The local application-data directory is unavailable.".to_string())?
        .join("Francium");
    let event_loop = EventLoopBuilder::<AppEvent>::with_user_event().build();
    let window = WindowBuilder::new()
        .with_title("Francium")
        .with_inner_size(LogicalSize::new(1200.0, 800.0))
        .with_min_inner_size(LogicalSize::new(640.0, 420.0))
        // Frameless; `window_chrome` owns the frame, so tao's own shadow and
        // resize border are turned off.
        .with_decorations(false)
        .with_undecorated_shadow(false)
        .with_window_icon(icon::window_icon())
        .build(&event_loop)
        .map_err(|error| format!("Cannot create the browser window: {error}"))?;

    let proxy = event_loop.create_proxy();
    let mut browser = Browser::new(&window, proxy, app_data)?;
    let mut modifiers = ModifiersState::default();
    let mut next_hibernate = Instant::now() + Duration::from_secs(60);

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::WaitUntil(next_hibernate);
        match event {
            Event::NewEvents(StartCause::ResumeTimeReached { .. }) => {
                if let Err(error) = browser.hibernate_idle_tabs() {
                    show_error(&error);
                }
                next_hibernate = Instant::now() + Duration::from_secs(60);
                *control_flow = ControlFlow::WaitUntil(next_hibernate);
            }
            Event::UserEvent(AppEvent::CloseWindow)
            | Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                if let Err(error) = browser.save_session() {
                    show_error(&error);
                }
                std::process::exit(0);
            }
            Event::WindowEvent {
                event: WindowEvent::ThemeChanged(theme),
                ..
            } => browser.set_theme(&window, theme),
            Event::UserEvent(message) => {
                if let Err(error) = browser.handle_event(message, &window) {
                    show_error(&error);
                }
            }
            Event::WindowEvent {
                event: WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. },
                ..
            } => {
                if let Err(error) = browser.resize(&window) {
                    show_error(&error);
                }
            }
            Event::WindowEvent {
                event: WindowEvent::ModifiersChanged(state),
                ..
            } => modifiers = state,
            Event::WindowEvent {
                event: WindowEvent::KeyboardInput { event, .. },
                ..
            } if event.state == ElementState::Pressed => {
                if let Some(command) = keyboard_command(event.physical_key, modifiers) {
                    if let Err(error) = browser.hotkey(command, &window) {
                        show_error(&error);
                    }
                }
            }
            _ => {}
        }
    });
}

fn keyboard_command(key: KeyCode, modifiers: ModifiersState) -> Option<&'static str> {
    let control = modifiers.control_key();
    let alt = modifiers.alt_key();
    let shift = modifiers.shift_key();
    match (control, alt, shift, key) {
        (true, false, false, KeyCode::KeyT) => Some("new"),
        (true, false, false, KeyCode::KeyW) => Some("close-active"),
        (true, false, false, KeyCode::KeyL) | (false, true, false, KeyCode::KeyD) => Some("focus"),
        (true, false, true, KeyCode::KeyA) => Some("search-tabs"),
        (true, false, false, KeyCode::KeyK) => Some("search-tabs"),
        (true, false, false, KeyCode::Tab) => Some("next"),
        (true, false, true, KeyCode::KeyR) => Some("reader-toggle"),
        (true, false, false, KeyCode::KeyR) => Some("reload"),
        (true, false, true, KeyCode::KeyT) => Some("undo-close"),
        (true, false, false, KeyCode::KeyP) => Some("print"),
        (true, false, false, KeyCode::KeyF) => Some("find"),
        (true, false, false, KeyCode::Equal) => Some("zoom-in"),
        (true, false, false, KeyCode::Minus) => Some("zoom-out"),
        (true, false, false, KeyCode::Digit0) => Some("zoom-reset"),
        (false, true, false, KeyCode::ArrowLeft) | (false, false, false, KeyCode::Backspace) => {
            Some("back")
        }
        (false, true, false, KeyCode::ArrowRight) | (false, false, true, KeyCode::Backspace) => {
            Some("forward")
        }
        (false, false, false, KeyCode::F5) => Some("reload"),
        (false, false, false, KeyCode::F11) => Some("focus-mode"),
        (false, false, false, KeyCode::F12) => Some("devtools"),
        (false, false, false, KeyCode::Escape) => Some("overlay-close"),
        _ => None,
    }
}

fn show_error(message: &str) {
    let title: Vec<u16> = "Francium".encode_utf16().chain(Some(0)).collect();
    let text: Vec<u16> = message.encode_utf16().chain(Some(0)).collect();
    unsafe {
        MessageBoxW(0, text.as_ptr(), title.as_ptr(), MB_OK | MB_ICONERROR);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_requested_keyboard_shortcuts() {
        let control = ModifiersState::CONTROL;
        let alt = ModifiersState::ALT;
        assert_eq!(keyboard_command(KeyCode::KeyT, control), Some("new"));
        assert_eq!(
            keyboard_command(KeyCode::KeyW, control),
            Some("close-active")
        );
        assert_eq!(keyboard_command(KeyCode::KeyL, control), Some("focus"));
        assert_eq!(keyboard_command(KeyCode::Tab, control), Some("next"));
        assert_eq!(keyboard_command(KeyCode::KeyD, alt), Some("focus"));
        assert_eq!(
            keyboard_command(
                KeyCode::KeyA,
                ModifiersState::CONTROL | ModifiersState::SHIFT
            ),
            Some("search-tabs")
        );
        assert_eq!(keyboard_command(KeyCode::ArrowLeft, alt), Some("back"));
        assert_eq!(
            keyboard_command(KeyCode::Backspace, ModifiersState::empty()),
            Some("back")
        );
        assert_eq!(
            keyboard_command(KeyCode::Backspace, ModifiersState::SHIFT),
            Some("forward")
        );
        assert_eq!(keyboard_command(KeyCode::ArrowRight, alt), Some("forward"));
        assert_eq!(
            keyboard_command(KeyCode::F5, ModifiersState::empty()),
            Some("reload")
        );
        assert_eq!(
            keyboard_command(KeyCode::F12, ModifiersState::empty()),
            Some("devtools")
        );
        assert_eq!(
            keyboard_command(KeyCode::F11, ModifiersState::empty()),
            Some("focus-mode")
        );
        assert_eq!(
            keyboard_command(
                KeyCode::KeyR,
                ModifiersState::CONTROL | ModifiersState::SHIFT
            ),
            Some("reader-toggle")
        );
    }
}
