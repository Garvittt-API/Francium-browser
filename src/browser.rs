use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use tao::event_loop::EventLoopProxy;
use tao::window::Window;
use url::Url;
use wry::{PageLoadEvent, WebContext, WebView, WebViewBuilder};

use crate::ui;

const NEW_TAB_SESSION_URL: &str = "francium://newtab";

#[derive(Debug)]
pub enum AppEvent {
    Ui(String),
    UiReady,
    PageUrl(u64, String),
    PageTitle(u64, String),
}

struct Tab {
    id: u64,
    title: String,
    url: String,
    favicon: String,
    is_new_tab: bool,
    bounds: ui::ContentBounds,
    webview: WebView,
}

pub struct Browser {
    proxy: EventLoopProxy<AppEvent>,
    web_context: WebContext,
    shell: WebView,
    shell_width: f64,
    ui_ready: bool,
    tabs: Vec<Tab>,
    active_id: u64,
    next_id: u64,
    session_file: PathBuf,
}

impl Browser {
    pub fn new(
        window: &Window,
        proxy: EventLoopProxy<AppEvent>,
        data_directory: PathBuf,
    ) -> Result<Self, String> {
        fs::create_dir_all(&data_directory)
            .map_err(|error| format!("Cannot create {}: {error}", data_directory.display()))?;
        let session_file = data_directory.join("session.json");
        let web_data = data_directory.join("WebView2");
        let mut web_context = WebContext::new(Some(web_data));

        let ui_proxy = proxy.clone();
        let shell_width = ui::logical_width(window);
        let shell = WebViewBuilder::new_with_web_context(&mut web_context)
            .with_html(&ui::toolbar_html())
            .with_bounds(ui::shell_bounds(window))
            .with_devtools(true)
            .with_ipc_handler(move |request| {
                let _ = ui_proxy.send_event(AppEvent::Ui(request.body().clone()));
            })
            .with_on_page_load_handler({
                let proxy = proxy.clone();
                move |event, _| {
                    if matches!(event, PageLoadEvent::Finished) {
                        let _ = proxy.send_event(AppEvent::UiReady);
                    }
                }
            })
            .build_as_child(window)
            .map_err(|error| format!("Cannot create Francium toolbar: {error}"))?;

        let mut browser = Self {
            proxy,
            web_context,
            shell,
            shell_width,
            ui_ready: false,
            tabs: Vec::new(),
            active_id: 0,
            next_id: 1,
            session_file,
        };

        let restored = load_session(&browser.session_file);
        if restored.is_empty() {
            browser.create_tab(window, None)?;
        } else {
            for url in restored {
                browser.create_tab(window, Some(url))?;
            }
        }
        browser.active_id = browser.tabs[0].id;
        browser.update_visibility()?;
        Ok(browser)
    }

    pub fn handle_event(&mut self, event: AppEvent, window: &Window) -> Result<(), String> {
        match event {
            AppEvent::Ui(message) => self.handle_ui(&message, window)?,
            AppEvent::UiReady => {
                self.ui_ready = true;
                self.render()?;
            }
            AppEvent::PageUrl(id, url) => {
                if url != "about:blank" {
                    let mut update_ui = false;
                    if let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id == id) {
                        tab.url = url;
                        tab.is_new_tab = false;
                        update_ui = id == self.active_id;
                    }
                    if let Some(tab) = self.tabs.iter().find(|tab| tab.id == id) {
                        let script = format!(
                            "(function(){{var l=document.querySelector('link[rel~=icon]');window.ipc.postMessage(JSON.stringify({{cmd:'favicon',id:{id},value:l?l.href:''}}));}})();"
                        );
                        let _ = tab.webview.evaluate_script(&script);
                    }
                    if update_ui {
                        self.render()?;
                    }
                }
            }
            AppEvent::PageTitle(id, title) => {
                let mut update_ui = false;
                if let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id == id) {
                    tab.title = if title.trim().is_empty() {
                        "New tab".to_string()
                    } else {
                        title
                    };
                    update_ui = id == self.active_id;
                }
                if update_ui {
                    self.render()?;
                }
            }
        }
        Ok(())
    }

    pub fn resize(&mut self, window: &Window) -> Result<(), String> {
        let shell_width = ui::logical_width(window);
        if self.shell_width != shell_width {
            self.shell
                .set_bounds(ui::shell_bounds(window))
                .map_err(display_error)?;
            self.shell_width = shell_width;
        }
        let bounds = ui::bounds(window);
        for tab in &mut self.tabs {
            if tab.bounds != bounds {
                tab.webview
                    .set_bounds(bounds.rect())
                    .map_err(display_error)?;
                tab.bounds = bounds;
            }
        }
        Ok(())
    }

    pub fn save_session(&self) -> Result<(), String> {
        let urls: Vec<&str> = self
            .tabs
            .iter()
            .map(|tab| {
                if tab.is_new_tab {
                    NEW_TAB_SESSION_URL
                } else {
                    tab.url.as_str()
                }
            })
            .collect();
        let content = serde_json::to_string_pretty(&json!({ "urls": urls }))
            .map_err(|error| format!("Cannot serialize session: {error}"))?;
        fs::write(&self.session_file, content)
            .map_err(|error| format!("Cannot save {}: {error}", self.session_file.display()))
    }

    pub fn hotkey(&mut self, command: &str, window: &Window) -> Result<(), String> {
        let previous_id = self.active_id;
        match command {
            "new" => self.new_tab(window)?,
            "close-active" => self.close_tab(self.active_id, window)?,
            "focus" => {
                if self.ui_ready {
                    self.shell
                        .evaluate_script("document.getElementById('address').focus();document.getElementById('address').select();")
                        .map_err(display_error)?;
                }
            }
            "back" => self.back()?,
            "forward" => self.forward()?,
            "reload" => self.reload()?,
            "next" => self.next_tab()?,
            "devtools" => self.devtools(),
            _ => {}
        }
        self.sync_active(previous_id)
    }

    fn handle_ui(&mut self, raw: &str, window: &Window) -> Result<(), String> {
        let message = ui::command(raw).ok_or_else(|| "Invalid toolbar message.".to_string())?;
        let previous_id = self.active_id;
        match message["cmd"].as_str().unwrap_or_default() {
            "new" => self.new_tab(window)?,
            "switch" => {
                if let Some(id) = message["id"].as_u64() {
                    self.switch_tab(id)?;
                }
            }
            "close" => {
                if let Some(id) = message["id"].as_u64() {
                    self.close_tab(id, window)?;
                }
            }
            "close-active" => self.close_tab(self.active_id, window)?,
            "navigate" => {
                let address = message["value"].as_str().unwrap_or_default();
                self.navigate(address)?;
            }
            "back" => self.back()?,
            "forward" => self.forward()?,
            "reload" => self.reload()?,
            "home" => self.home()?,
            "next" => self.next_tab()?,
            "devtools" => self.devtools(),
            "favicon" => {
                if let Some(id) = message["id"].as_u64() {
                    let value = message["value"].as_str().unwrap_or_default().to_string();
                    if let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id == id) {
                        tab.favicon = value;
                    }
                }
            }
            _ => return Err("Unknown toolbar command.".to_string()),
        }
        self.sync_active(previous_id)
    }

    fn create_tab(&mut self, window: &Window, initial_url: Option<String>) -> Result<u64, String> {
        let id = self.next_id;
        self.next_id += 1;
        let is_new_tab = initial_url
            .as_deref()
            .is_none_or(|url| url == NEW_TAB_SESSION_URL || url == "about:blank");
        let url = initial_url.unwrap_or_else(|| "about:blank".to_string());
        let title = if is_new_tab {
            "New tab".to_string()
        } else {
            "Loading...".to_string()
        };
        let bounds = ui::bounds(window);

        let title_proxy = self.proxy.clone();
        let url_proxy = self.proxy.clone();
        let builder = WebViewBuilder::new_with_web_context(&mut self.web_context)
            .with_bounds(bounds.rect())
            .with_visible(false)
            .with_devtools(true)
            .with_ipc_handler({
                let proxy = self.proxy.clone();
                move |request| {
                    let _ = proxy.send_event(AppEvent::Ui(request.body().clone()));
                }
            })
            .with_document_title_changed_handler(move |title| {
                let _ = title_proxy.send_event(AppEvent::PageTitle(id, title));
            })
            .with_on_page_load_handler(move |_, url| {
                let _ = url_proxy.send_event(AppEvent::PageUrl(id, url));
            });
        let builder = if is_new_tab {
            builder.with_html(ui::newtab_html())
        } else {
            builder.with_url(&url)
        };
        let webview = builder
            .build_as_child(window)
            .map_err(|error| format!("Cannot create tab: {error}"))?;

        self.tabs.push(Tab {
            id,
            title,
            url: if is_new_tab { String::new() } else { url },
            favicon: if is_new_tab {
                ui::newtab_favicon().to_string()
            } else {
                String::new()
            },
            is_new_tab,
            bounds,
            webview,
        });
        Ok(id)
    }

    fn new_tab(&mut self, window: &Window) -> Result<(), String> {
        self.active_id = self.create_tab(window, None)?;
        Ok(())
    }

    fn switch_tab(&mut self, id: u64) -> Result<(), String> {
        if self.tabs.iter().any(|tab| tab.id == id) {
            self.active_id = id;
        }
        Ok(())
    }

    fn close_tab(&mut self, id: u64, window: &Window) -> Result<(), String> {
        let Some(index) = self.tabs.iter().position(|tab| tab.id == id) else {
            return Ok(());
        };
        let was_active = self.active_id == id;
        if was_active {
            let next_id = if self.tabs.len() == 1 {
                self.create_tab(window, None)?
            } else {
                self.tabs
                    .get(index + 1)
                    .or_else(|| {
                        index
                            .checked_sub(1)
                            .and_then(|previous| self.tabs.get(previous))
                    })
                    .map(|tab| tab.id)
                    .ok_or_else(|| "Cannot select a replacement tab.".to_string())?
            };
            self.tabs
                .iter()
                .find(|tab| tab.id == next_id)
                .ok_or_else(|| "Cannot find the replacement tab.".to_string())?
                .webview
                .set_visible(true)
                .map_err(display_error)?;
            self.active_id = next_id;
        }
        self.tabs.remove(index);
        Ok(())
    }

    fn navigate(&mut self, input: &str) -> Result<(), String> {
        let target = resolve_address(input);
        let tab = self.active_tab_mut()?;
        tab.webview.load_url(&target).map_err(display_error)?;
        tab.url = target;
        tab.title = "Loading...".to_string();
        tab.is_new_tab = false;
        Ok(())
    }

    fn home(&mut self) -> Result<(), String> {
        let tab = self.active_tab_mut()?;
        let html = ui::newtab_html();
        tab.webview.load_html(&html).map_err(display_error)?;
        tab.url.clear();
        tab.title = "New tab".to_string();
        tab.is_new_tab = true;
        tab.favicon = ui::newtab_favicon().to_string();
        Ok(())
    }

    fn back(&self) -> Result<(), String> {
        self.active_tab()?.webview.go_back().map_err(display_error)
    }

    fn forward(&self) -> Result<(), String> {
        self.active_tab()?
            .webview
            .go_forward()
            .map_err(display_error)
    }

    fn reload(&self) -> Result<(), String> {
        self.active_tab()?.webview.reload().map_err(display_error)
    }

    fn next_tab(&mut self) -> Result<(), String> {
        if self.tabs.len() > 1 {
            let index = self
                .tabs
                .iter()
                .position(|tab| tab.id == self.active_id)
                .unwrap_or(0);
            self.active_id = self.tabs[(index + 1) % self.tabs.len()].id;
        }
        Ok(())
    }

    fn devtools(&self) {
        if let Ok(tab) = self.active_tab() {
            tab.webview.open_devtools();
        }
    }

    fn update_visibility(&self) -> Result<(), String> {
        let active = self.active_tab()?;
        active.webview.set_visible(true).map_err(display_error)?;
        for tab in self.tabs.iter().filter(|tab| tab.id != self.active_id) {
            tab.webview.set_visible(false).map_err(display_error)?;
        }
        Ok(())
    }

    fn sync_active(&self, previous_id: u64) -> Result<(), String> {
        if previous_id == self.active_id {
            return self.render();
        }

        self.active_tab()?
            .webview
            .set_visible(true)
            .map_err(display_error)?;
        self.render()?;
        if let Some(previous) = self.tabs.iter().find(|tab| tab.id == previous_id) {
            previous.webview.set_visible(false).map_err(display_error)?;
        }
        Ok(())
    }

    fn render(&self) -> Result<(), String> {
        if !self.ui_ready {
            return Ok(());
        }
        let active = self.active_tab()?;
        let state = json!({
            "active": self.active_id,
            "url": active.url,
            "tabs": self.tabs.iter().map(|tab| {
                json!({
                    "id": tab.id,
                    "title": tab.title,
                    "url": tab.url,
                    "favicon": tab.favicon,
                })
            }).collect::<Vec<Value>>(),
        });
        let script = format!("window.updateState({});", state);
        self.shell.evaluate_script(&script).map_err(display_error)
    }

    fn active_tab(&self) -> Result<&Tab, String> {
        self.tabs
            .iter()
            .find(|tab| tab.id == self.active_id)
            .ok_or_else(|| "There is no active tab.".to_string())
    }

    fn active_tab_mut(&mut self) -> Result<&mut Tab, String> {
        self.tabs
            .iter_mut()
            .find(|tab| tab.id == self.active_id)
            .ok_or_else(|| "There is no active tab.".to_string())
    }
}

fn resolve_address(input: &str) -> String {
    let input = input.trim();
    if input.is_empty() {
        return "about:blank".to_string();
    }

    if let Ok(url) = Url::parse(input)
        && matches!(url.scheme(), "http" | "https")
    {
        return url.to_string();
    }

    if !input.contains("://")
        && !input.chars().any(char::is_whitespace)
        && input.contains('.')
        && let Ok(url) = Url::parse(&format!("https://{input}"))
    {
        return url.to_string();
    }

    let mut search = Url::parse("https://duckduckgo.com/").expect("static search URL is valid");
    search.query_pairs_mut().append_pair("q", input);
    search.to_string()
}

fn load_session(path: &Path) -> Vec<String> {
    let Ok(data) = fs::read_to_string(path) else {
        return Vec::new();
    };
    let Ok(value) = serde_json::from_str::<Value>(&data) else {
        return Vec::new();
    };
    value
        .get("urls")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|url| {
            *url == NEW_TAB_SESSION_URL
                || *url == "about:blank"
                || url.starts_with("https://")
                || url.starts_with("http://")
        })
        .map(str::to_string)
        .collect()
}

fn display_error(error: impl std::fmt::Display) -> String {
    error.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn address_resolution_supports_urls_hosts_and_search_terms() {
        assert_eq!(
            resolve_address("https://example.com/a"),
            "https://example.com/a"
        );
        assert_eq!(resolve_address("example.com"), "https://example.com/");
        assert_eq!(
            resolve_address("francium search"),
            "https://duckduckgo.com/?q=francium+search"
        );
        assert_eq!(resolve_address(""), "about:blank");
    }

    #[test]
    fn session_restores_explicit_and_legacy_new_tabs() {
        let path =
            std::env::temp_dir().join(format!("francium-session-{}.json", std::process::id()));
        fs::write(
            &path,
            json!({ "urls": [NEW_TAB_SESSION_URL, "about:blank", "https://example.com"] })
                .to_string(),
        )
        .unwrap();

        let urls = load_session(&path);
        fs::remove_file(path).unwrap();
        assert_eq!(
            urls,
            vec![NEW_TAB_SESSION_URL, "about:blank", "https://example.com"]
        );
    }
}
