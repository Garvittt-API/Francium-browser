use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};
use tao::event_loop::EventLoopProxy;
use tao::window::Window;
use url::Url;
use wry::{PageLoadEvent, WebContext, WebView, WebViewBuilder};

use crate::ui;

const NEW_TAB_SESSION_URL: &str = "francium://newtab";
const NEW_TAB_PAGE_TITLE: &str = "New tab - Francium";
const PRIVACY_SCRIPT: &str = include_str!("../ui/privacy.js");
const AD_HOSTS: &[&str] = &[
    "doubleclick.net",
    "googlesyndication.com",
    "adservice.google.com",
    "adnxs.com",
    "adform.net",
    "adsystem.com",
];
const TRACKER_HOSTS: &[&str] = &[
    "google-analytics.com",
    "googletagmanager.com",
    "facebook.net",
    "scorecardresearch.com",
    "segment.io",
    "hotjar.com",
];

#[derive(Debug)]
pub enum AppEvent {
    Ui(String),
    UiReady,
    PageUrl(u64, String),
    PageTitle(u64, String),
    UpgradeHttp(u64, String),
    BlockHttp(u64, String),
}

struct Tab {
    id: u64,
    title: String,
    url: String,
    favicon: String,
    is_new_tab: bool,
    bounds: ui::ContentBounds,
    blocked_http: Option<String>,
    last_active: Instant,
    privacy: PrivacyStats,
    webview: Option<WebView>,
}

pub struct Browser {
    proxy: EventLoopProxy<AppEvent>,
    web_context: WebContext,
    shell: WebView,
    settings_view: Option<WebView>,
    shell_width: f64,
    ui_ready: bool,
    compact_mode: bool,
    tabs: Vec<Tab>,
    active_id: u64,
    next_id: u64,
    session_file: PathBuf,
    settings_file: PathBuf,
    settings: Settings,
    fingerprint_seed: u32,
    strict_https: Arc<AtomicBool>,
    session_privacy: PrivacyStats,
}

#[derive(Clone, Debug, Default)]
struct PrivacyStats {
    blocked_ads: u64,
    blocked_trackers: u64,
    hidden_banners: u64,
    top_domains: BTreeMap<String, u64>,
}

impl PrivacyStats {
    fn record(&mut self, kind: &str, domain: Option<&str>) {
        match kind {
            "ad" | "ad_element" => self.blocked_ads += 1,
            "tracker" => self.blocked_trackers += 1,
            "banner" => self.hidden_banners += 1,
            _ => return,
        }
        if matches!(kind, "ad" | "tracker")
            && let Some(domain) = domain
        {
            *self.top_domains.entry(domain.to_string()).or_default() += 1;
        }
    }

    fn value(&self) -> Value {
        let mut domains: Vec<_> = self
            .top_domains
            .iter()
            .map(|(domain, count)| (domain, count))
            .collect();
        domains.sort_by(|(left_domain, left_count), (right_domain, right_count)| {
            right_count
                .cmp(left_count)
                .then_with(|| left_domain.cmp(right_domain))
        });
        json!({
            "ads": self.blocked_ads,
            "trackers": self.blocked_trackers,
            "banners": self.hidden_banners,
            "domains": domains.into_iter().take(10).map(|(domain, count)| {
                json!({"domain": domain, "count": count})
            }).collect::<Vec<_>>(),
        })
    }
}

#[derive(Clone, Debug)]
struct Settings {
    block_ads_trackers: bool,
    hide_cookie_banners: bool,
    fingerprint_noise: bool,
    tab_hibernate_minutes: u64,
    strict_https: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            block_ads_trackers: true,
            hide_cookie_banners: true,
            fingerprint_noise: true,
            tab_hibernate_minutes: 15,
            strict_https: false,
        }
    }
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
        let settings_file = data_directory.join("settings.json");
        let settings = load_settings(&settings_file)?;
        let fingerprint_seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos() as u32)
            .unwrap_or_default()
            ^ std::process::id();
        let strict_https = Arc::new(AtomicBool::new(settings.strict_https));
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
            settings_view: None,
            shell_width,
            ui_ready: false,
            compact_mode: false,
            tabs: Vec::new(),
            active_id: 0,
            next_id: 1,
            session_file,
            settings_file,
            settings,
            fingerprint_seed,
            strict_https,
            session_privacy: PrivacyStats::default(),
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
                        tab.blocked_http = None;
                        update_ui = id == self.active_id;
                    }
                    if let Some(tab) = self.tabs.iter().find(|tab| tab.id == id)
                        && let Some(webview) = &tab.webview
                    {
                        let script = format!(
                            "(function(){{var l=document.querySelector('link[rel~=icon]');window.ipc.postMessage(JSON.stringify({{cmd:'favicon',id:{id},value:l?l.href:''}}));}})();"
                        );
                        let _ = webview.evaluate_script(&script);
                    }
                    if update_ui {
                        self.render()?;
                    }
                }
            }
            AppEvent::PageTitle(id, title) => {
                let mut update_ui = false;
                if let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id == id) {
                    if title == NEW_TAB_PAGE_TITLE {
                        tab.url.clear();
                        tab.is_new_tab = true;
                        tab.favicon = ui::newtab_favicon().to_string();
                    } else if !title.trim().is_empty() {
                        tab.is_new_tab = false;
                    }
                    tab.title = if title.trim().is_empty() || title == NEW_TAB_PAGE_TITLE {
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
            AppEvent::UpgradeHttp(id, url) => {
                let secure_url = upgrade_http_url(&url);
                if let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id == id) {
                    if let Some(webview) = &tab.webview {
                        webview.load_url(&secure_url).map_err(display_error)?;
                    }
                    tab.url = secure_url;
                    tab.title = "Loading...".to_string();
                    tab.is_new_tab = false;
                    tab.blocked_http = None;
                    if id == self.active_id {
                        self.render()?;
                    }
                }
            }
            AppEvent::BlockHttp(id, url) => self.block_http(id, &url)?,
        }
        Ok(())
    }

    fn focus_address(&self) -> Result<(), String> {
        if self.ui_ready {
            self.shell
                .evaluate_script("document.getElementById('address').focus();document.getElementById('address').select();")
                .map_err(display_error)?;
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
                if let Some(webview) = &tab.webview {
                    webview.set_bounds(bounds.rect()).map_err(display_error)?;
                }
                tab.bounds = bounds;
            }
        }
        if let Some(settings_view) = &self.settings_view {
            settings_view
                .set_bounds(ui::settings_bounds(window))
                .map_err(display_error)?;
        }
        Ok(())
    }

    pub fn hibernate_idle_tabs(&mut self) -> Result<(), String> {
        let minutes = self.settings.tab_hibernate_minutes;
        if minutes == 0 {
            return Ok(());
        }
        let idle_for = Duration::from_secs(minutes.saturating_mul(60));
        let now = Instant::now();
        let mut hibernated = false;
        for tab in &mut self.tabs {
            if should_hibernate_tab(
                tab.id == self.active_id,
                tab.is_new_tab,
                tab.last_active,
                now,
                idle_for,
            ) && tab.webview.take().is_some()
            {
                hibernated = true;
            }
        }
        if hibernated {
            self.render()?;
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

    fn open_settings(&mut self, window: &Window) -> Result<(), String> {
        self.settings_view = None;
        let proxy = self.proxy.clone();
        let webview = WebViewBuilder::new_with_web_context(&mut self.web_context)
            .with_html(ui::settings_html())
            .with_bounds(ui::settings_bounds(window))
            .with_visible(false)
            .with_ipc_handler(move |request| {
                let _ = proxy.send_event(AppEvent::Ui(request.body().clone()));
            })
            .build_as_child(window)
            .map_err(|error| format!("Cannot create Francium settings view: {error}"))?;
        self.settings_view = Some(webview);
        if let Some(settings_view) = &self.settings_view {
            settings_view.set_visible(true).map_err(display_error)?;
        }
        Ok(())
    }

    fn close_settings(&self) -> Result<(), String> {
        if let Some(settings_view) = &self.settings_view {
            settings_view.set_visible(false).map_err(display_error)?;
        }
        Ok(())
    }

    fn update_setting(&mut self, key: &Value, value: &Value) -> Result<(), String> {
        let key = key
            .as_str()
            .ok_or_else(|| "Setting name must be a string.".to_string())?;
        let settings = updated_settings(&self.settings, key, value)?;
        save_settings(&self.settings_file, &settings)?;
        self.settings = settings;
        self.strict_https
            .store(self.settings.strict_https, Ordering::Relaxed);

        let privacy_settings = privacy_settings_value(&self.settings).to_string();
        let script = format!(
            "if(window.__franciumSetPrivacySettings)window.__franciumSetPrivacySettings({privacy_settings});"
        );
        for tab in &self.tabs {
            if let Some(webview) = &tab.webview {
                webview.evaluate_script(&script).map_err(display_error)?;
            }
        }
        if self.settings.tab_hibernate_minutes != 0 {
            self.hibernate_idle_tabs()?;
        }
        self.render()
    }

    pub fn hotkey(&mut self, command: &str, window: &Window) -> Result<(), String> {
        let previous_id = self.active_id;
        match command {
            "new" => self.new_tab(window)?,
            "close-active" => self.close_tab(self.active_id, window)?,
            "focus" => self.focus_address()?,
            "back" => self.back()?,
            "forward" => self.forward()?,
            "reload" => self.reload()?,
            "next" => self.next_tab()?,
            "devtools" => self.devtools(),
            "focus-mode" => self.compact_mode = !self.compact_mode,
            _ => {}
        }
        self.sync_active(previous_id, window)
    }

    fn handle_ui(&mut self, raw: &str, window: &Window) -> Result<(), String> {
        let message = ui::command(raw).ok_or_else(|| "Invalid toolbar message.".to_string())?;
        let previous_id = self.active_id;
        let command = message["cmd"].as_str().unwrap_or_default();
        if matches!(
            command,
            "new"
                | "switch"
                | "close"
                | "close-active"
                | "navigate"
                | "back"
                | "forward"
                | "reload"
                | "home"
                | "next"
        ) {
            self.close_settings()?;
        }
        match command {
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
            "settings" => self.open_settings(window)?,
            "settings-close" => self.close_settings()?,
            "settings-ready" => {}
            "setting" => self.update_setting(&message["key"], &message["value"])?,
            "focus" => {
                self.close_settings()?;
                self.focus_address()?;
            }
            "favicon" => {
                if let Some(id) = message["id"].as_u64() {
                    let value = message["value"].as_str().unwrap_or_default().to_string();
                    if let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id == id) {
                        tab.favicon = value;
                    }
                }
            }
            "privacy" => {
                if let (Some(id), Some(kind)) = (message["id"].as_u64(), message["kind"].as_str()) {
                    let domain = message["domain"].as_str().and_then(normalize_domain);
                    if let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id == id) {
                        tab.privacy.record(kind, domain.as_deref());
                        self.session_privacy.record(kind, domain.as_deref());
                    }
                }
            }
            _ => return Err("Unknown toolbar command.".to_string()),
        }
        self.sync_active(previous_id, window)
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
            blocked_http: None,
            last_active: Instant::now(),
            privacy: PrivacyStats::default(),
            webview: None,
        });
        self.ensure_tab_webview(window, id)?;
        Ok(id)
    }

    fn ensure_tab_webview(&mut self, window: &Window, id: u64) -> Result<(), String> {
        let Some(tab) = self.tabs.iter().find(|tab| tab.id == id) else {
            return Err("Cannot find the tab to activate.".to_string());
        };
        if tab.webview.is_some() {
            return Ok(());
        }
        let url = tab.url.clone();
        let bounds = tab.bounds;
        let is_new_tab = tab.is_new_tab;
        let blocked_http = tab.blocked_http.clone();

        let title_proxy = self.proxy.clone();
        let url_proxy = self.proxy.clone();
        let navigation_proxy = self.proxy.clone();
        let strict_https = self.strict_https.clone();
        let builder = WebViewBuilder::new_with_web_context(&mut self.web_context)
            .with_bounds(bounds.rect())
            .with_visible(false)
            .with_devtools(true)
            .with_initialization_script(privacy_initialization_script(
                id,
                &self.settings,
                self.fingerprint_seed,
            ))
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
            })
            .with_navigation_handler(move |url| {
                let Ok(parsed) = Url::parse(&url) else {
                    return true;
                };
                if parsed.scheme() != "http" {
                    return true;
                }
                let event = if strict_https.load(Ordering::Relaxed) {
                    AppEvent::BlockHttp(id, url)
                } else {
                    AppEvent::UpgradeHttp(id, url)
                };
                let _ = navigation_proxy.send_event(event);
                false
            });
        let builder = if let Some(blocked_url) = blocked_http {
            builder.with_html(http_block_page(&blocked_url))
        } else if is_new_tab {
            builder.with_html(ui::newtab_html())
        } else {
            builder.with_url(&url)
        };
        let webview = builder
            .build_as_child(window)
            .map_err(|error| format!("Cannot create tab: {error}"))?;
        self.tabs
            .iter_mut()
            .find(|tab| tab.id == id)
            .ok_or_else(|| "Cannot store the recreated tab.".to_string())?
            .webview = Some(webview);
        Ok(())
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
            self.ensure_tab_webview(window, next_id)?;
            self.tabs
                .iter()
                .find(|tab| tab.id == next_id)
                .and_then(|tab| tab.webview.as_ref())
                .ok_or_else(|| "Cannot find the replacement WebView.".to_string())?
                .set_visible(true)
                .map_err(display_error)?;
            self.active_id = next_id;
        }
        self.tabs.remove(index);
        Ok(())
    }

    fn navigate(&mut self, input: &str) -> Result<(), String> {
        if self.settings.strict_https && is_http_url(input.trim()) {
            return self.block_http(self.active_id, input.trim());
        }
        let target = parse_input(input);
        let tab = self.active_tab_mut()?;
        tab.webview
            .as_ref()
            .ok_or_else(|| "The active tab has no WebView.".to_string())?
            .load_url(&target)
            .map_err(display_error)?;
        tab.url = target;
        tab.title = "Loading...".to_string();
        tab.is_new_tab = false;
        tab.blocked_http = None;
        Ok(())
    }

    fn block_http(&mut self, id: u64, url: &str) -> Result<(), String> {
        let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id == id) else {
            return Ok(());
        };
        tab.blocked_http = Some(url.to_string());
        if let Some(webview) = &tab.webview {
            webview
                .load_html(&http_block_page(url))
                .map_err(display_error)?;
        }
        tab.url = url.to_string();
        tab.title = "Insecure HTTP blocked".to_string();
        tab.is_new_tab = false;
        if id == self.active_id {
            self.render()?;
        }
        Ok(())
    }

    fn home(&mut self) -> Result<(), String> {
        let tab = self.active_tab_mut()?;
        let html = ui::newtab_html();
        tab.webview
            .as_ref()
            .ok_or_else(|| "The active tab has no WebView.".to_string())?
            .load_html(&html)
            .map_err(display_error)?;
        tab.url.clear();
        tab.title = "New tab".to_string();
        tab.is_new_tab = true;
        tab.blocked_http = None;
        tab.favicon = ui::newtab_favicon().to_string();
        Ok(())
    }

    fn back(&self) -> Result<(), String> {
        self.active_webview()?.go_back().map_err(display_error)
    }

    fn forward(&self) -> Result<(), String> {
        self.active_webview()?.go_forward().map_err(display_error)
    }

    fn reload(&self) -> Result<(), String> {
        self.active_webview()?.reload().map_err(display_error)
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
        if let Ok(webview) = self.active_webview() {
            webview.open_devtools();
        }
    }

    fn update_visibility(&self) -> Result<(), String> {
        let active = self.active_tab()?;
        active
            .webview
            .as_ref()
            .ok_or_else(|| "The active tab has no WebView.".to_string())?
            .set_visible(true)
            .map_err(display_error)?;
        for tab in self.tabs.iter().filter(|tab| tab.id != self.active_id) {
            if let Some(webview) = &tab.webview {
                webview.set_visible(false).map_err(display_error)?;
            }
        }
        Ok(())
    }

    fn sync_active(&mut self, previous_id: u64, window: &Window) -> Result<(), String> {
        if previous_id == self.active_id {
            self.ensure_tab_webview(window, self.active_id)?;
            return self.render();
        }

        self.ensure_tab_webview(window, self.active_id)?;
        self.active_webview()?
            .set_visible(true)
            .map_err(display_error)?;
        let now = Instant::now();
        if let Some(active) = self.tabs.iter_mut().find(|tab| tab.id == self.active_id) {
            active.last_active = now;
        }
        self.render()?;
        if let Some(previous) = self.tabs.iter().find(|tab| tab.id == previous_id) {
            if let Some(webview) = &previous.webview {
                webview.set_visible(false).map_err(display_error)?;
            }
        }
        if let Some(previous) = self.tabs.iter_mut().find(|tab| tab.id == previous_id) {
            previous.last_active = now;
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
            "privacy": self.session_privacy.value(),
            "shield_active": self.settings.block_ads_trackers,
            "compact_mode": self.compact_mode,
            "tabs": self.tabs.iter().map(|tab| {
                json!({
                    "id": tab.id,
                    "title": tab.title,
                    "url": tab.url,
                    "favicon": tab.favicon,
                    "hibernated": tab.webview.is_none(),
                })
            }).collect::<Vec<Value>>(),
        });
        let script = format!("window.updateState({});", state);
        self.shell.evaluate_script(&script).map_err(display_error)?;
        let stats = self.session_privacy.value();
        let stats_script = format!(
            "if(window.updateSessionStats)window.updateSessionStats({});",
            stats
        );
        let settings_script = format!(
            "if(window.updateSettings)window.updateSettings({});",
            settings_ui_value(&self.settings)
        );
        if let Some(settings_view) = &self.settings_view {
            settings_view
                .evaluate_script(&settings_script)
                .map_err(display_error)?;
        }
        if active.is_new_tab {
            self.active_webview()?
                .evaluate_script(&stats_script)
                .map_err(display_error)?;
        }
        Ok(())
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

    fn active_webview(&self) -> Result<&WebView, String> {
        self.active_tab()?
            .webview
            .as_ref()
            .ok_or_else(|| "The active tab has no WebView.".to_string())
    }
}

fn should_hibernate_tab(
    is_active: bool,
    is_new_tab: bool,
    last_active: Instant,
    now: Instant,
    idle_for: Duration,
) -> bool {
    !is_active && !is_new_tab && now.saturating_duration_since(last_active) >= idle_for
}

fn parse_input(input: &str) -> String {
    let input = input.trim();
    if input.is_empty() {
        return "about:blank".to_string();
    }

    if let Some(bang_url) = expand_bang(input) {
        return bang_url;
    }

    if let Ok(url) = Url::parse(input)
        && url.scheme() == "https"
    {
        return url.to_string();
    }

    if is_http_url(input) {
        return upgrade_http_url(input);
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

fn expand_bang(input: &str) -> Option<String> {
    if !input.starts_with('!') {
        return None;
    }
    let (bang, query) = input[1..]
        .split_once(char::is_whitespace)
        .map_or((&input[1..], ""), |(bang, query)| (bang, query.trim()));
    let bang = bang.to_ascii_lowercase();
    let (base, key, prefix) = match bang.as_str() {
        "w" => ("https://en.wikipedia.org/w/index.php", "search", ""),
        "gh" => ("https://github.com/search", "q", ""),
        "hn" => ("https://hn.algolia.com/", "q", ""),
        "r" => ("https://www.reddit.com/search/", "q", ""),
        "yt" => ("https://www.youtube.com/results", "search_query", ""),
        "ddg" => ("https://duckduckgo.com/", "q", ""),
        "mdn" => ("https://developer.mozilla.org/en-US/search", "q", ""),
        "so" => ("https://stackoverflow.com/search", "q", ""),
        "npm" => ("https://www.npmjs.com/search", "q", ""),
        "crates" => ("https://crates.io/search", "q", ""),
        "g" => ("https://www.google.com/search", "q", ""),
        "k" | "kagi" => ("https://kagi.com/search", "q", ""),
        "wa" => ("https://www.wolframalpha.com/input/", "i", ""),
        "cgpt" => ("https://chatgpt.com/", "q", ""),
        "nebula" => ("https://nebula.tv/search", "q", ""),
        "helium" | "hcr" => ("https://github.com/search", "q", "repo:imputnet/helium "),
        "hcrw" | "heliumwindows" => (
            "https://github.com/search",
            "q",
            "repo:imputnet/helium-windows ",
        ),
        "bang" | "bangs" | "heliumbangs" => {
            let mut url = Url::parse("https://helium.computer/bangs").ok()?;
            url.set_fragment(Some(query));
            return Some(url.to_string());
        }
        _ => return None,
    };
    let mut url = Url::parse(base).ok()?;
    url.query_pairs_mut()
        .append_pair(key, &format!("{prefix}{query}"));
    Some(url.to_string())
}

fn is_http_url(input: &str) -> bool {
    Url::parse(input).is_ok_and(|url| url.scheme() == "http")
}

fn upgrade_http_url(input: &str) -> String {
    let Ok(mut url) = Url::parse(input) else {
        return input.to_string();
    };
    if url.scheme() == "http" {
        let _ = url.set_scheme("https");
    }
    url.to_string()
}

fn http_block_page(url: &str) -> String {
    let escaped = html_escape(url);
    format!(
        r#"<!doctype html><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>Insecure connection blocked</title><style>body{{margin:0;background:#f7f7f8;color:#1f1f1f;font:16px "Segoe UI",sans-serif;display:grid;min-height:100vh;place-items:center}}main{{max-width:560px;padding:32px}}h1{{font-size:24px}}code{{overflow-wrap:anywhere;color:#555}}p{{line-height:1.55}}</style><main><h1>Insecure connection blocked</h1><p>Strict HTTPS is enabled. Francium did not load this HTTP address.</p><code>{escaped}</code><p>Try entering the address again with HTTPS or turn off Strict HTTPS in settings.</p></main>"#
    )
}

fn html_escape(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn normalize_domain(input: &str) -> Option<String> {
    let url = Url::parse(&format!("https://{input}/")).ok()?;
    if url.path() != "/" || url.query().is_some() || url.fragment().is_some() {
        return None;
    }
    let host = url.host_str()?.trim_end_matches('.').to_ascii_lowercase();
    (!host.is_empty()).then_some(host)
}

fn privacy_settings_value(settings: &Settings) -> Value {
    json!({
        "block_ads_trackers": settings.block_ads_trackers,
        "hide_cookie_banners": settings.hide_cookie_banners,
        "fingerprint_noise": settings.fingerprint_noise,
    })
}

fn settings_ui_value(settings: &Settings) -> Value {
    json!({
        "block_ads_trackers": settings.block_ads_trackers,
        "hide_cookie_banners": settings.hide_cookie_banners,
        "fingerprint_noise": settings.fingerprint_noise,
        "tab_hibernate_minutes": settings.tab_hibernate_minutes,
        "strict_https": settings.strict_https,
    })
}

fn updated_settings(current: &Settings, key: &str, value: &Value) -> Result<Settings, String> {
    let mut settings = current.clone();
    match key {
        "block_ads_trackers" => {
            settings.block_ads_trackers = value
                .as_bool()
                .ok_or_else(|| "block_ads_trackers must be a boolean.".to_string())?;
        }
        "hide_cookie_banners" => {
            settings.hide_cookie_banners = value
                .as_bool()
                .ok_or_else(|| "hide_cookie_banners must be a boolean.".to_string())?;
        }
        "fingerprint_noise" => {
            settings.fingerprint_noise = value
                .as_bool()
                .ok_or_else(|| "fingerprint_noise must be a boolean.".to_string())?;
        }
        "tab_hibernate_minutes" => {
            settings.tab_hibernate_minutes = match value.as_u64() {
                Some(minutes @ (0 | 5 | 15 | 30)) => minutes,
                _ => return Err("tab_hibernate_minutes must be 0, 5, 15, or 30.".to_string()),
            };
        }
        "strict_https" => {
            settings.strict_https = value
                .as_bool()
                .ok_or_else(|| "strict_https must be a boolean.".to_string())?;
        }
        _ => return Err(format!("Unknown setting: {key}")),
    }
    Ok(settings)
}

fn privacy_initialization_script(id: u64, settings: &Settings, fingerprint_seed: u32) -> String {
    let ad_hosts = json!(AD_HOSTS).to_string();
    let tracker_hosts = json!(TRACKER_HOSTS).to_string();
    let config = privacy_settings_value(settings).to_string();
    PRIVACY_SCRIPT
        .replace("__TAB_ID__", &id.to_string())
        .replace("__AD_HOSTS__", &ad_hosts)
        .replace("__TRACKER_HOSTS__", &tracker_hosts)
        .replace("__SETTINGS__", &config)
        .replace("__FINGERPRINT_SEED__", &fingerprint_seed.to_string())
}

fn load_settings(path: &Path) -> Result<Settings, String> {
    if !path.exists() {
        let settings = Settings::default();
        save_settings(path, &settings)?;
        return Ok(settings);
    }
    let content = fs::read_to_string(path)
        .map_err(|error| format!("Cannot read {}: {error}", path.display()))?;
    let value = serde_json::from_str::<Value>(&content)
        .map_err(|error| format!("Cannot parse {}: {error}", path.display()))?;
    if !value.is_object() {
        return Err(format!(
            "Settings file {} must contain an object.",
            path.display()
        ));
    }
    Ok(Settings {
        block_ads_trackers: setting_bool(&value, "block_ads_trackers", true)?,
        hide_cookie_banners: setting_bool(&value, "hide_cookie_banners", true)?,
        fingerprint_noise: setting_bool(&value, "fingerprint_noise", true)?,
        tab_hibernate_minutes: match value.get("tab_hibernate_minutes") {
            None => 15,
            Some(value) => match value.as_u64() {
                Some(0 | 5 | 15 | 30) => value.as_u64().unwrap_or_default(),
                _ => {
                    return Err(format!(
                        "Invalid tab_hibernate_minutes in {}.",
                        path.display()
                    ));
                }
            },
        },
        strict_https: setting_bool(&value, "strict_https", false)?,
    })
}

fn setting_bool(value: &Value, key: &str, default: bool) -> Result<bool, String> {
    match value.get(key) {
        None => Ok(default),
        Some(value) => value
            .as_bool()
            .ok_or_else(|| format!("Setting {key} must be a boolean.")),
    }
}

fn save_settings(path: &Path, settings: &Settings) -> Result<(), String> {
    let content = serde_json::to_string_pretty(&json!({
        "block_ads_trackers": settings.block_ads_trackers,
        "hide_cookie_banners": settings.hide_cookie_banners,
        "fingerprint_noise": settings.fingerprint_noise,
        "tab_hibernate_minutes": settings.tab_hibernate_minutes,
        "strict_https": settings.strict_https,
    }))
    .map_err(|error| format!("Cannot serialize settings: {error}"))?;
    fs::write(path, content).map_err(|error| format!("Cannot save {}: {error}", path.display()))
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
            parse_input("https://example.com/a"),
            "https://example.com/a"
        );
        assert_eq!(parse_input("example.com"), "https://example.com/");
        assert_eq!(
            parse_input("francium search"),
            "https://duckduckgo.com/?q=francium+search"
        );
        assert_eq!(parse_input(""), "about:blank");
        assert_eq!(
            parse_input("http://example.com/a?x=1"),
            "https://example.com/a?x=1"
        );
        assert_eq!(parse_input("example"), "https://duckduckgo.com/?q=example");
    }

    #[test]
    fn local_bangs_resolve_directly_to_search_urls() {
        assert_eq!(parse_input("!gh rust"), "https://github.com/search?q=rust");
        assert_eq!(
            parse_input("!w orange browser"),
            "https://en.wikipedia.org/w/index.php?search=orange+browser"
        );
        assert_eq!(
            parse_input("!k privacy browser"),
            "https://kagi.com/search?q=privacy+browser"
        );
        assert_eq!(
            parse_input("!wa sqrt(2)"),
            "https://www.wolframalpha.com/input/?i=sqrt%282%29"
        );
        assert_eq!(
            parse_input("!nebula science"),
            "https://nebula.tv/search?q=science"
        );
        assert_eq!(
            parse_input("!hcrw webview"),
            "https://github.com/search?q=repo%3Aimputnet%2Fhelium-windows+webview"
        );
    }

    #[test]
    fn strict_https_block_page_escapes_the_supplied_address() {
        assert!(is_http_url("http://example.com"));
        assert!(!is_http_url("https://example.com"));
        assert!(http_block_page("http://example.com/?a=1&b=2").contains("&amp;"));
        assert!(parse_input("https://example.com").starts_with("https://"));
    }

    #[test]
    fn privacy_script_uses_local_rules_and_default_enabled_toggles() {
        let script = privacy_initialization_script(17, &Settings::default(), 123456);
        assert!(script.contains("\"block_ads_trackers\":true"));
        assert!(script.contains("\"hide_cookie_banners\":true"));
        assert!(script.contains("\"fingerprint_noise\":true"));
        assert!(script.contains("doubleclick.net"));
        assert!(script.contains("google-analytics.com"));
        assert!(script.contains("__franciumSetPrivacySettings"));
        assert!(script.contains("const fingerprintSeed = 123456"));
        assert!(script.contains("\"hardwareConcurrency\""));
        assert!(script.contains("\"deviceMemory\""));
        assert!(script.contains("getImageData"));
        assert!(script.contains("toDataURL"));
        assert!(script.contains("getFloatTimeDomainData"));
        assert!(!script.contains("userAgent"));
        assert!(!script.contains("timeZone"));
        assert!(!script.contains("__AD_HOSTS__"));
        assert!(!script.contains("__SETTINGS__"));
        assert!(!script.contains("__FINGERPRINT_SEED__"));
    }

    #[test]
    fn privacy_domains_are_normalized_before_counting() {
        assert_eq!(
            normalize_domain("WWW.Example.com"),
            Some("www.example.com".to_string())
        );
        assert_eq!(normalize_domain("https://example.com"), None);
    }

    #[test]
    fn hibernation_never_targets_active_or_new_tab_views() {
        let now = Instant::now();
        let last_active = now.checked_sub(Duration::from_secs(60)).unwrap();
        let idle_for = Duration::from_secs(30);
        assert!(should_hibernate_tab(
            false,
            false,
            last_active,
            now,
            idle_for
        ));
        assert!(!should_hibernate_tab(
            true,
            false,
            last_active,
            now,
            idle_for
        ));
        assert!(!should_hibernate_tab(
            false,
            true,
            last_active,
            now,
            idle_for
        ));
        assert!(!should_hibernate_tab(false, false, now, now, idle_for));
    }

    #[test]
    fn settings_updates_validate_values_and_keep_defaults_for_other_fields() {
        let defaults = Settings::default();
        let updated = updated_settings(&defaults, "strict_https", &json!(true)).unwrap();
        assert!(updated.strict_https);
        assert!(updated.block_ads_trackers);
        assert_eq!(
            updated_settings(&defaults, "tab_hibernate_minutes", &json!(1)).unwrap_err(),
            "tab_hibernate_minutes must be 0, 5, 15, or 30."
        );
        assert!(updated_settings(&defaults, "unknown", &json!(true)).is_err());
        assert_eq!(settings_ui_value(&defaults)["tab_hibernate_minutes"], 15);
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
