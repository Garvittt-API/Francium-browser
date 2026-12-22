use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};
use tao::event_loop::EventLoopProxy;
use tao::window::Window;
use url::Url;
use wry::{PageLoadEvent, WebContext, WebView, WebViewBuilder, WebViewExtWindows};

use crate::ui;

const NEW_TAB_SESSION_URL: &str = "francium://newtab";
const NEW_TAB_PAGE_TITLE: &str = "New tab - Francium";
const PRIVACY_SCRIPT: &str = include_str!("../ui/privacy.js");
const ERUDA_SCRIPT: &str = include_str!("../ui/vendor/eruda.min.js");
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

const SWP_NOMOVE: u32 = 0x0002;
const SWP_NOSIZE: u32 = 0x0001;
const SWP_NOACTIVATE: u32 = 0x0010;
const SWP_SHOWWINDOW: u32 = 0x0040;
const HWND_TOP: isize = 0;
const HWND_BOTTOM: isize = 1;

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
}

#[derive(Debug)]
pub enum AppEvent {
    Ui(String),
    UiReady,
    PageUrl(u64, String),
    PageTitle(u64, String),
    UpgradeHttp(u64, String),
    BlockHttp(u64, String),
    DownloadStarted(String, PathBuf),
    DownloadCompleted(String, Option<PathBuf>, bool),
}

#[derive(Clone, Debug)]
struct DownloadEntry {
    url: String,
    filename: String,
    path: Option<PathBuf>,
    status: String,
}

struct Tab {
    id: u64,
    title: String,
    url: String,
    favicon: String,
    is_new_tab: bool,
    workspace: String,
    group: Option<String>,
    reader_mode: bool,
    eruda_active: bool,
    zoom: f64,
    bounds: ui::ContentBounds,
    applied_bounds: Option<ui::ViewBounds>,
    visible: bool,
    blocked_http: Option<String>,
    last_active: Instant,
    privacy: PrivacyStats,
    webview: Option<WebView>,
}

impl Tab {
    fn url_origin(&self) -> Option<String> {
        let url = Url::parse(&self.url).ok()?;
        let mut origin = url.origin().ascii_serialization();
        if origin == "null" {
            origin.clear();
        }
        (!origin.is_empty()).then_some(origin)
    }
}

#[derive(Clone, Debug)]
struct ClosedTab {
    url: String,
    title: String,
    workspace: String,
    index: usize,
}

#[derive(Clone, Debug)]
struct TabAssignment {
    url: String,
    workspace: String,
    group: Option<String>,
}

#[derive(Clone, Debug)]
struct GroupsState {
    workspaces: Vec<String>,
    active_workspace: String,
    split_ratio: f64,
    split_tabs: Option<(usize, usize)>,
    assignments: Vec<TabAssignment>,
}

impl Default for GroupsState {
    fn default() -> Self {
        Self {
            workspaces: vec!["Default".to_string()],
            active_workspace: "Default".to_string(),
            split_ratio: 0.5,
            split_tabs: None,
            assignments: Vec::new(),
        }
    }
}

#[derive(Clone, Debug)]
struct Bookmark {
    url: String,
    title: String,
    tags: Vec<String>,
}

#[derive(Clone, Debug)]
struct HistoryEntry {
    url: String,
    title: String,
    visited_at: u64,
}

#[derive(Clone, Copy, Debug)]
struct SplitView {
    first: u64,
    second: u64,
    ratio: f64,
}

pub struct Browser {
    proxy: EventLoopProxy<AppEvent>,
    web_context: WebContext,
    shell: WebView,
    shell_width: f64,
    shell_height: f64,
    overlay_open: bool,
    find_open: bool,
    ui_ready: bool,
    compact_mode: bool,
    focus_mode: bool,
    sidebar_pinned: bool,
    more_open: bool,
    panel_mode: String,
    context_tab: Option<u64>,
    tabs: Vec<Tab>,
    active_id: u64,
    next_id: u64,
    session_file: PathBuf,
    settings_file: PathBuf,
    groups_file: PathBuf,
    bookmarks_file: PathBuf,
    history_file: PathBuf,
    zoom_file: PathBuf,
    ui_log_file: PathBuf,
    settings: Settings,
    groups: GroupsState,
    bookmarks: Vec<Bookmark>,
    history: Vec<HistoryEntry>,
    zoom_origins: BTreeMap<String, f64>,
    downloads_file: PathBuf,
    downloads: Vec<DownloadEntry>,
    split_view: Option<SplitView>,
    closed_tabs: Vec<ClosedTab>,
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
    vertical_tabs: bool,
}

#[derive(Clone, Debug, PartialEq)]
struct PanelCommandState {
    overlay_open: bool,
    panel_mode: String,
    sidebar_pinned: bool,
    more_open: bool,
}

fn panel_command_state(command: &str, current: PanelCommandState) -> Option<PanelCommandState> {
    let mut state = current;
    match command {
        "settings" => {
            state.overlay_open = true;
            state.panel_mode = "settings".to_string();
            state.sidebar_pinned = true;
        }
        "downloads-open" => {
            state.overlay_open = true;
            state.panel_mode = "downloads".to_string();
            state.sidebar_pinned = true;
        }
        "sidebar-toggle" => {
            state.sidebar_pinned = !state.sidebar_pinned;
            state.overlay_open = state.sidebar_pinned;
            state.panel_mode = if state.sidebar_pinned {
                "sidebar".to_string()
            } else {
                String::new()
            };
        }
        "more" => state.more_open = !state.more_open,
        _ => return None,
    }
    Some(state)
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            block_ads_trackers: true,
            hide_cookie_banners: true,
            fingerprint_noise: true,
            tab_hibernate_minutes: 15,
            strict_https: false,
            vertical_tabs: false,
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
        let groups_file = data_directory.join("groups.json");
        let bookmarks_file = data_directory.join("bookmarks.json");
        let history_file = data_directory.join("history.json");
        let zoom_file = data_directory.join("zoom.json");
        let ui_log_file = data_directory.join("ui.log");
        let downloads_file = data_directory.join("downloads.json");
        let settings = load_settings(&settings_file)?;
        let mut groups = load_groups(&groups_file)?;
        let bookmarks = load_bookmarks(&bookmarks_file)?;
        let history = load_history(&history_file)?;
        let zoom_origins = load_zoom(&zoom_file)?;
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
        let shell_height = ui::TOOLBAR_HEIGHT;
        let shell = WebViewBuilder::new_with_web_context(&mut web_context)
            .with_html(&ui::toolbar_html())
            .with_bounds(ui::shell_bounds(window, false))
            .with_transparent(true)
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
        shell
            .set_background_color((0, 0, 0, 0))
            .map_err(|error| format!("Cannot make Francium toolbar transparent: {error}"))?;

        let mut browser = Self {
            proxy,
            web_context,
            shell,
            shell_width,
            shell_height,
            overlay_open: false,
            find_open: false,
            ui_ready: false,
            compact_mode: false,
            focus_mode: false,
            sidebar_pinned: false,
            more_open: false,
            panel_mode: String::new(),
            context_tab: None,
            tabs: Vec::new(),
            active_id: 0,
            next_id: 1,
            session_file,
            settings_file,
            groups_file,
            bookmarks_file,
            history_file,
            zoom_file,
            ui_log_file,
            settings,
            groups: groups.clone(),
            bookmarks,
            history,
            zoom_origins,
            downloads_file: downloads_file.clone(),
            downloads: load_downloads(&downloads_file)?,
            split_view: None,
            closed_tabs: Vec::new(),
            fingerprint_seed,
            strict_https,
            session_privacy: PrivacyStats::default(),
        };

        let restored = load_session(&browser.session_file);
        if restored.is_empty() {
            browser.create_tab(window, None)?;
        } else {
            for (index, url) in restored.into_iter().enumerate() {
                let id = browser.create_tab(window, Some(url.clone()))?;
                let assignment = groups
                    .assignments
                    .get(index)
                    .filter(|assignment| assignment.url == url)
                    .or_else(|| {
                        groups
                            .assignments
                            .iter()
                            .find(|assignment| assignment.url == url)
                    })
                    .cloned();
                if let Some(assignment) = assignment {
                    if !groups.workspaces.contains(&assignment.workspace) {
                        groups.workspaces.push(assignment.workspace.clone());
                    }
                    let tab = browser
                        .tabs
                        .iter_mut()
                        .find(|tab| tab.id == id)
                        .ok_or_else(|| "Cannot restore tab workspace.".to_string())?;
                    tab.workspace = assignment.workspace.clone();
                    tab.group = assignment.group.clone();
                }
            }
        }
        if !browser
            .tabs
            .iter()
            .any(|tab| tab.workspace == groups.active_workspace)
        {
            groups.active_workspace = browser.tabs[0].workspace.clone();
        }
        browser.groups = groups;
        browser.active_id = browser
            .tabs
            .iter()
            .find(|tab| tab.workspace == browser.groups.active_workspace)
            .map(|tab| tab.id)
            .unwrap_or(browser.tabs[0].id);
        if browser.settings.vertical_tabs {
            browser.open_overlay(window)?;
            browser.panel_mode = "sidebar".to_string();
            browser.sidebar_pinned = true;
        }
        if let Some((first, second)) = browser.groups.split_tabs
            && first < browser.tabs.len()
            && second < browser.tabs.len()
            && first != second
            && browser.tabs[first].workspace == browser.groups.active_workspace
            && browser.tabs[second].workspace == browser.groups.active_workspace
        {
            browser.split_view = Some(SplitView {
                first: browser.tabs[first].id,
                second: browser.tabs[second].id,
                ratio: browser.groups.split_ratio,
            });
            browser.active_id = browser.tabs[first].id;
        }
        browser.update_visibility(window)?;
        browser.save_groups()?;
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
                        tab.reader_mode = false;
                        tab.eruda_active = false;
                        tab.blocked_http = None;
                        if let Some(zoom) = tab
                            .url_origin()
                            .and_then(|origin| self.zoom_origins.get(&origin).copied())
                        {
                            tab.zoom = zoom;
                            if let Some(webview) = &tab.webview {
                                let _ = webview.zoom(zoom);
                            }
                        }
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
                        tab.reader_mode = false;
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
                self.record_history(id)?;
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
                    tab.reader_mode = false;
                    tab.blocked_http = None;
                    if id == self.active_id {
                        self.render()?;
                    }
                }
            }
            AppEvent::BlockHttp(id, url) => self.block_http(id, &url)?,
            AppEvent::DownloadStarted(url, path) => {
                let filename = path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or("download")
                    .to_string();
                self.downloads.push(DownloadEntry {
                    url,
                    filename,
                    path: Some(path),
                    status: "downloading".to_string(),
                });
                self.save_downloads()?;
                self.render()?;
            }
            AppEvent::DownloadCompleted(url, path, success) => {
                if let Some(entry) = self
                    .downloads
                    .iter_mut()
                    .rev()
                    .find(|entry| entry.url == url)
                {
                    entry.path = path;
                    entry.status = if success { "done" } else { "cancelled" }.to_string();
                }
                self.save_downloads()?;
                self.render()?;
            }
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
        let shell_height = ui::logical_height(window);
        let target_shell_height = if self.overlay_open {
            shell_height
        } else if self.find_open {
            ui::TOOLBAR_HEIGHT + 44.0
        } else {
            ui::TOOLBAR_HEIGHT
        };
        if self.shell_width != shell_width || self.shell_height != target_shell_height {
            let bounds = if self.find_open {
                ui::find_bounds(window)
            } else {
                ui::shell_bounds(window, self.overlay_open)
            };
            self.shell.set_bounds(bounds).map_err(display_error)?;
            if self.overlay_open {
                set_shell_z_order(&self.shell, true)?;
            }
            self.shell_width = shell_width;
            self.shell_height = target_shell_height;
        }
        let bounds = ui::bounds(window);
        for tab in &mut self.tabs {
            tab.bounds = bounds;
        }
        self.layout_tab_views()?;
        self.render()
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
                tab.visible,
                tab.is_new_tab,
                tab.last_active,
                now,
                idle_for,
            ) && tab.webview.take().is_some()
            {
                tab.visible = false;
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
            .map_err(|error| format!("Cannot save {}: {error}", self.session_file.display()))?;
        self.save_groups()
    }

    fn save_downloads(&self) -> Result<(), String> {
        save_downloads(&self.downloads_file, &self.downloads)
    }

    fn open_overlay(&mut self, window: &Window) -> Result<(), String> {
        if self.overlay_open {
            return Ok(());
        }
        self.overlay_open = true;
        self.shell
            .set_bounds(ui::shell_bounds(window, true))
            .map_err(display_error)?;
        set_shell_z_order(&self.shell, true)?;
        self.shell_width = ui::logical_width(window);
        self.shell_height = ui::logical_height(window);
        self.render()?;
        Ok(())
    }

    fn close_overlay(&mut self, window: &Window) -> Result<(), String> {
        if !self.overlay_open {
            return Ok(());
        }
        self.overlay_open = false;
        self.shell
            .set_bounds(ui::shell_bounds(window, false))
            .map_err(display_error)?;
        set_shell_z_order(&self.shell, false)?;
        self.shell_width = ui::logical_width(window);
        self.shell_height = ui::TOOLBAR_HEIGHT;
        self.more_open = false;
        self.panel_mode.clear();
        self.sidebar_pinned = false;
        self.render()?;
        Ok(())
    }

    fn open_find(&mut self, window: &Window) -> Result<(), String> {
        self.find_open = true;
        self.shell
            .set_bounds(ui::find_bounds(window))
            .map_err(display_error)?;
        self.shell_width = ui::logical_width(window);
        self.shell_height = ui::TOOLBAR_HEIGHT + 44.0;
        Ok(())
    }

    fn close_find(&mut self, window: &Window) -> Result<(), String> {
        self.find_open = false;
        self.shell
            .set_bounds(ui::shell_bounds(window, self.overlay_open))
            .map_err(display_error)?;
        if self.overlay_open {
            set_shell_z_order(&self.shell, true)?;
        }
        self.shell_width = ui::logical_width(window);
        self.shell_height = if self.overlay_open {
            ui::logical_height(window)
        } else {
            ui::TOOLBAR_HEIGHT
        };
        Ok(())
    }

    fn open_settings(&mut self, window: &Window) -> Result<(), String> {
        let state = panel_command_state("settings", self.current_panel_state())
            .ok_or_else(|| "Cannot open settings.".to_string())?;
        self.open_overlay(window)?;
        self.panel_mode = state.panel_mode;
        self.sidebar_pinned = state.sidebar_pinned;
        self.render()?;
        Ok(())
    }

    fn current_panel_state(&self) -> PanelCommandState {
        PanelCommandState {
            overlay_open: self.overlay_open,
            panel_mode: self.panel_mode.clone(),
            sidebar_pinned: self.sidebar_pinned,
            more_open: self.more_open,
        }
    }

    fn close_settings(&mut self, window: &Window) -> Result<(), String> {
        self.panel_mode.clear();
        self.sidebar_pinned = false;
        self.close_overlay(window)?;
        self.render()?;
        Ok(())
    }

    fn update_setting(
        &mut self,
        key: &Value,
        value: &Value,
        window: &Window,
    ) -> Result<(), String> {
        let key = key
            .as_str()
            .ok_or_else(|| "Setting name must be a string.".to_string())?;
        let settings = updated_settings(&self.settings, key, value)?;
        save_settings(&self.settings_file, &settings)?;
        self.settings = settings;
        if self.settings.vertical_tabs {
            self.open_overlay(window)?;
            self.panel_mode = "sidebar".to_string();
            self.sidebar_pinned = true;
        }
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
            "devtools" => self.toggle_eruda()?,
            "reader-toggle" => self.toggle_reader()?,
            "undo-close" => self.undo_close(window)?,
            "print" => self
                .active_webview()?
                .evaluate_script("window.print();")
                .map_err(display_error)?,
            "find" => self
                .shell
                .evaluate_script("window.openFindBar();")
                .map_err(display_error)?,
            "zoom-in" => self.zoom_step(0.1)?,
            "zoom-out" => self.zoom_step(-0.1)?,
            "zoom-reset" => self.set_zoom(1.0)?,
            "focus-mode" => {
                self.compact_mode = !self.compact_mode;
                if self.compact_mode {
                    self.panel_mode.clear();
                    self.sidebar_pinned = false;
                }
            }
            "focus-toggle" => {
                self.focus_mode = !self.focus_mode;
                if self.focus_mode {
                    self.panel_mode.clear();
                    self.sidebar_pinned = false;
                }
            }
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
            self.close_settings(window)?;
        }
        match command {
            "ui-start" => {
                append_ui_log(&self.ui_log_file, "ui-start")?;
            }
            "ui-overlay-start" => {
                append_ui_log(&self.ui_log_file, "ui-overlay-start")?;
            }
            "ui-toolbar-start" => {
                append_ui_log(&self.ui_log_file, "ui-toolbar-start")?;
            }
            "ui-click" => {
                let control = message["control"].as_str().unwrap_or_default();
                append_ui_log(&self.ui_log_file, &format!("click:{control}"))?;
            }
            "ui-error" => {
                let error = message["message"].as_str().unwrap_or_default();
                let source = message["source"].as_str().unwrap_or_default();
                let line = message["line"].as_u64().unwrap_or_default();
                append_ui_log(
                    &self.ui_log_file,
                    &format!("error:{error} source={source} line={line}"),
                )?;
            }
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
            "devtools" => self.toggle_eruda()?,
            "settings" => self.open_settings(window)?,
            "shield-open" => {
                self.open_overlay(window)?;
                self.panel_mode = "shield".to_string();
                self.sidebar_pinned = true;
            }
            "settings-close" => self.close_settings(window)?,
            "settings-ready" | "browser-overlay-ready" => {}
            "overlay-open" => self.open_overlay(window)?,
            "overlay-close" => self.close_overlay(window)?,
            "more" => {
                let state = panel_command_state("more", self.current_panel_state())
                    .ok_or_else(|| "Cannot toggle More menu.".to_string())?;
                self.more_open = state.more_open;
                if self.more_open {
                    self.open_overlay(window)?;
                    self.panel_mode = "more".to_string();
                    self.sidebar_pinned = true;
                } else {
                    self.close_overlay(window)?;
                    self.panel_mode.clear();
                    self.sidebar_pinned = false;
                }
            }
            "find-open" => self.open_find(window)?,
            "find-close" => self.close_find(window)?,
            "find" => {
                let query = message["value"].as_str().unwrap_or_default();
                let backward = message["backward"].as_bool().unwrap_or(false);
                let script = format!(
                    "window.find({query:?},false,{backward},true,false,true,false);",
                    query = query,
                    backward = backward
                );
                self.active_webview()?
                    .evaluate_script(&script)
                    .map_err(display_error)?;
            }
            "shortcut" => {
                let command = message["command"].as_str().unwrap_or_default();
                self.handle_shortcut(command, window)?;
            }
            "navigate-new-tab" => {
                let url = message["value"].as_str().unwrap_or_default();
                self.create_tab(window, Some(url.to_string()))?;
                self.active_id = self.tabs.last().map(|tab| tab.id).unwrap_or(self.active_id);
            }
            "setting" => self.update_setting(&message["key"], &message["value"], window)?,
            "undo-close" => self.undo_close(window)?,
            "print" => self
                .active_webview()?
                .evaluate_script("window.print();")
                .map_err(display_error)?,
            "zoom-in" => self.zoom_step(0.1)?,
            "zoom-out" => self.zoom_step(-0.1)?,
            "zoom-reset" => self.set_zoom(1.0)?,
            "focus-toggle" => {
                self.focus_mode = !self.focus_mode;
                if self.focus_mode {
                    self.panel_mode.clear();
                    self.sidebar_pinned = false;
                }
            }
            "sidebar-toggle" | "sidebar-pin" => {
                let state = panel_command_state("sidebar-toggle", self.current_panel_state())
                    .ok_or_else(|| "Cannot toggle sidebar.".to_string())?;
                if state.overlay_open {
                    self.open_overlay(window)?;
                } else {
                    self.close_overlay(window)?;
                }
                self.sidebar_pinned = state.sidebar_pinned;
                self.panel_mode = state.panel_mode;
            }
            "panel-close" => self.close_settings(window)?,
            "library-open" => {
                self.open_overlay(window)?;
                self.panel_mode = "library".to_string();
                self.sidebar_pinned = true;
            }
            "downloads-open" => {
                let state = panel_command_state("downloads-open", self.current_panel_state())
                    .ok_or_else(|| "Cannot open downloads.".to_string())?;
                self.open_overlay(window)?;
                self.panel_mode = state.panel_mode;
                self.sidebar_pinned = state.sidebar_pinned;
            }
            "downloads-clear" => {
                self.downloads.clear();
                self.save_downloads()?;
            }
            "download-remove" => {
                let url = message["url"].as_str().unwrap_or_default();
                self.downloads.retain(|download| download.url != url);
                self.save_downloads()?;
            }
            "download-open-folder" => {
                let path = message["path"].as_str().unwrap_or_default();
                open_download_folder(path)?;
            }
            "tab-menu" => {
                if let Some(id) = message["id"].as_u64()
                    && self.tabs.iter().any(|tab| tab.id == id)
                {
                    self.context_tab = Some(id);
                    self.panel_mode = "context".to_string();
                    self.sidebar_pinned = true;
                }
            }
            "workspace-create" => {
                let name = message["name"].as_str().unwrap_or_default();
                self.create_workspace(name, window)?;
            }
            "workspace-switch" => {
                let name = message["name"].as_str().unwrap_or_default();
                self.switch_workspace(name, window)?;
            }
            "workspace-sleep" => self.hibernate_workspace(window)?,
            "tab-sleep" => {
                if let Some(id) = message["id"].as_u64() {
                    self.sleep_tab(id, window)?;
                }
                self.panel_mode = "sidebar".to_string();
                self.context_tab = None;
                self.sidebar_pinned = true;
            }
            "tab-sleep-others" => {
                self.sleep_other_tabs()?;
                self.panel_mode = "sidebar".to_string();
                self.context_tab = None;
                self.sidebar_pinned = true;
            }
            "tab-group" => {
                if let (Some(id), Some(name)) = (message["id"].as_u64(), message["name"].as_str()) {
                    self.set_tab_group(id, name)?;
                }
            }
            "tab-close-others" => self.close_other_tabs()?,
            "split-toggle" => self.toggle_split()?,
            "split-with" => {
                if let Some(id) = message["id"].as_u64() {
                    self.split_with(id)?;
                }
            }
            "split-close" => self.close_split()?,
            "split-ratio" => {
                let ratio = message["ratio"]
                    .as_f64()
                    .ok_or_else(|| "Split ratio must be a number.".to_string())?;
                self.set_split_ratio(ratio)?;
            }
            "reader-toggle" => self.toggle_reader()?,
            "reader-exit" => self.exit_reader()?,
            "reader-state" => {
                let enabled = message["enabled"]
                    .as_bool()
                    .ok_or_else(|| "Reader state must be a boolean.".to_string())?;
                if let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id == self.active_id) {
                    tab.reader_mode = enabled;
                }
            }
            "bookmark-toggle" => self.toggle_bookmark(Vec::new())?,
            "bookmark-add" => self.add_bookmark(parse_tags(&message["tags"]))?,
            "bookmark-remove" => {
                let url = message["url"].as_str().unwrap_or_default();
                self.remove_bookmark(url)?;
            }
            "focus" => {
                self.close_settings(window)?;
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
            workspace: self.groups.active_workspace.clone(),
            group: None,
            reader_mode: false,
            eruda_active: false,
            zoom: 1.0,
            bounds,
            applied_bounds: None,
            visible: false,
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
        let target_bounds = self.target_bounds(id, bounds);

        let title_proxy = self.proxy.clone();
        let url_proxy = self.proxy.clone();
        let navigation_proxy = self.proxy.clone();
        let download_proxy = self.proxy.clone();
        let download_complete_proxy = self.proxy.clone();
        let download_block_proxy = download_complete_proxy.clone();
        let strict_https = self.strict_https.clone();
        let builder = WebViewBuilder::new_with_web_context(&mut self.web_context)
            .with_bounds(target_bounds.rect())
            .with_visible(false)
            .with_initialization_script(privacy_initialization_script(
                id,
                &self.settings,
                self.fingerprint_seed,
            ))
            .with_initialization_script(ui::navigation_script())
            .with_initialization_script(ui::reader_script())
            .with_download_started_handler(move |url, path| {
                let downloads = std::env::var_os("USERPROFILE")
                    .map(PathBuf::from)
                    .unwrap_or_else(std::env::temp_dir)
                    .join("Downloads");
                let _ = fs::create_dir_all(&downloads);
                let filename = path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or("download");
                let mut target = downloads.join(filename);
                let stem = Path::new(filename)
                    .file_stem()
                    .and_then(|stem| stem.to_str())
                    .unwrap_or("download");
                let extension = Path::new(filename)
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .unwrap_or("");
                let mut counter = 1;
                while target.exists() {
                    target = downloads.join(format!(
                        "{stem} ({counter}){ext}",
                        ext = if extension.is_empty() {
                            String::new()
                        } else {
                            format!(".{extension}")
                        }
                    ));
                    counter += 1;
                }
                if is_dangerous_download(filename) {
                    let _ = download_block_proxy
                        .send_event(AppEvent::DownloadCompleted(url, None, false));
                    return false;
                }
                *path = target;
                let _ = download_proxy.send_event(AppEvent::DownloadStarted(url, path.clone()));
                true
            })
            .with_download_completed_handler(move |url, path, success| {
                let _ = download_complete_proxy
                    .send_event(AppEvent::DownloadCompleted(url, path, success));
            })
            .with_ipc_handler({
                let proxy = self.proxy.clone();
                move |request| {
                    let _ = proxy.send_event(AppEvent::Ui(request.body().clone()));
                }
            })
            .with_document_title_changed_handler(move |title| {
                let _ = title_proxy.send_event(AppEvent::PageTitle(id, title));
            })
            .with_on_page_load_handler(move |event, url| {
                if matches!(event, PageLoadEvent::Finished) {
                    let _ = url_proxy.send_event(AppEvent::PageUrl(id, url));
                }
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
        let tab = self
            .tabs
            .iter_mut()
            .find(|tab| tab.id == id)
            .ok_or_else(|| "Cannot store the recreated tab.".to_string())?;
        tab.webview = Some(webview);
        tab.applied_bounds = Some(target_bounds);
        Ok(())
    }

    fn new_tab(&mut self, window: &Window) -> Result<(), String> {
        self.active_id = self.create_tab(window, None)?;
        self.save_groups()
    }

    fn switch_tab(&mut self, id: u64) -> Result<(), String> {
        if let Some(tab) = self.tabs.iter().find(|tab| tab.id == id) {
            self.groups.active_workspace = tab.workspace.clone();
            self.active_id = id;
            if self
                .split_view
                .is_some_and(|split| split.first != id && split.second != id)
            {
                self.split_view = None;
            }
            self.save_groups()?;
        }
        Ok(())
    }

    fn close_tab(&mut self, id: u64, window: &Window) -> Result<(), String> {
        let Some(index) = self.tabs.iter().position(|tab| tab.id == id) else {
            return Ok(());
        };
        if let Some(tab) = self.tabs.get(index) {
            push_closed_tab(
                &mut self.closed_tabs,
                ClosedTab {
                    url: tab.url.clone(),
                    title: tab.title.clone(),
                    workspace: tab.workspace.clone(),
                    index,
                },
            );
        }
        if self
            .split_view
            .is_some_and(|split| split.first == id || split.second == id)
        {
            self.split_view = None;
        }
        let was_active = self.active_id == id;
        if was_active {
            let current_workspace = self.tabs[index].workspace.clone();
            let next_id = if self.tabs.len() == 1 {
                self.create_tab(window, None)?
            } else {
                self.tabs
                    .iter()
                    .filter(|tab| tab.id != id && tab.workspace == current_workspace)
                    .next()
                    .or_else(|| self.tabs.iter().find(|tab| tab.id != id))
                    .map(|tab| tab.id)
                    .ok_or_else(|| "Cannot select a replacement tab.".to_string())?
            };
            self.ensure_tab_webview(window, next_id)?;
            if let Some(next) = self.tabs.iter().find(|tab| tab.id == next_id) {
                self.groups.active_workspace = next.workspace.clone();
            }
            self.active_id = next_id;
        }
        self.tabs.remove(index);
        self.save_groups()
    }

    fn undo_close(&mut self, window: &Window) -> Result<(), String> {
        let Some(closed) = self.closed_tabs.pop() else {
            return Ok(());
        };
        let id = self.create_tab(window, Some(closed.url))?;
        let index = closed.index.min(self.tabs.len().saturating_sub(1));
        let tab = self
            .tabs
            .pop()
            .ok_or_else(|| "Cannot restore closed tab.".to_string())?;
        self.tabs.insert(index, tab);
        if let Some(tab) = self.tabs.get_mut(index) {
            tab.title = closed.title;
            tab.workspace = closed.workspace;
        }
        self.active_id = id;
        Ok(())
    }

    fn zoom_step(&mut self, step: f64) -> Result<(), String> {
        let current = self.active_tab()?.zoom;
        self.set_zoom(current + step)
    }

    fn set_zoom(&mut self, zoom: f64) -> Result<(), String> {
        let zoom = clamp_zoom(zoom);
        let origin = self.active_tab()?.url_origin();
        if let Some(origin) = origin {
            self.zoom_origins.insert(origin, zoom);
            save_zoom(&self.zoom_file, &self.zoom_origins)?;
        }
        {
            let tab = self.active_tab_mut()?;
            tab.zoom = zoom;
            tab.webview
                .as_ref()
                .ok_or_else(|| "The active tab has no WebView.".to_string())?
                .zoom(zoom)
                .map_err(display_error)?;
        }
        self.shell
            .evaluate_script(&format!("window.showZoom({zoom});"))
            .map_err(display_error)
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
        tab.reader_mode = false;
        tab.blocked_http = None;
        Ok(())
    }

    fn handle_shortcut(&mut self, command: &str, window: &Window) -> Result<(), String> {
        match command {
            "new" => self.new_tab(window)?,
            "close-active" => self.close_tab(self.active_id, window)?,
            "focus" => self.focus_address()?,
            "back" => self.back()?,
            "forward" => self.forward()?,
            "reload" => self.reload()?,
            "next" => self.next_tab()?,
            "undo-close" => self.undo_close(window)?,
            "reader-toggle" => self.toggle_reader()?,
            "print" => self
                .active_webview()?
                .evaluate_script("window.print();")
                .map_err(display_error)?,
            "focus-mode" => self.compact_mode = !self.compact_mode,
            "find" => self
                .shell
                .evaluate_script("window.openFindBar();")
                .map_err(display_error)?,
            "zoom-in" => self.zoom_step(0.1)?,
            "zoom-out" => self.zoom_step(-0.1)?,
            "zoom-reset" => self.set_zoom(1.0)?,
            "devtools" => self.toggle_eruda()?,
            _ => {}
        }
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
        tab.reader_mode = false;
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
        tab.reader_mode = false;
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
        let workspace_tabs: Vec<_> = self
            .tabs
            .iter()
            .filter(|tab| tab.workspace == self.groups.active_workspace)
            .map(|tab| tab.id)
            .collect();
        if workspace_tabs.len() > 1 {
            let index = workspace_tabs
                .iter()
                .position(|id| *id == self.active_id)
                .unwrap_or(0);
            let next = workspace_tabs[(index + 1) % workspace_tabs.len()];
            if self
                .split_view
                .is_some_and(|split| split.first != next && split.second != next)
            {
                self.split_view = None;
            }
            self.active_id = next;
        }
        Ok(())
    }

    fn toggle_eruda(&mut self) -> Result<(), String> {
        let active = self.active_tab()?.eruda_active;
        if active {
            self.active_webview()?
                .evaluate_script(
                    "if(window.eruda){if(typeof window.eruda.destroy==='function'){window.eruda.destroy();}else{window.eruda.hide();}}",
                )
                .map_err(display_error)?;
            self.active_tab_mut()?.eruda_active = false;
            return Ok(());
        }
        self.active_webview()?
            .evaluate_script(ERUDA_SCRIPT)
            .map_err(display_error)?;
        self.active_webview()?
            .evaluate_script(
                "if(window.eruda){window.eruda.init({useShadowDom:true});window.eruda.show();}",
            )
            .map_err(display_error)?;
        self.active_tab_mut()?.eruda_active = true;
        Ok(())
    }

    fn update_visibility(&mut self, window: &Window) -> Result<(), String> {
        let visible_ids = self.visible_tab_ids();
        for id in &visible_ids {
            self.ensure_tab_webview(window, *id)?;
        }
        self.layout_tab_views()?;
        for tab in &mut self.tabs {
            if visible_ids.contains(&tab.id) && !tab.visible {
                tab.webview
                    .as_ref()
                    .ok_or_else(|| "A visible tab has no WebView.".to_string())?
                    .set_visible(true)
                    .map_err(display_error)?;
                tab.visible = true;
            }
        }
        for tab in &mut self.tabs {
            if !visible_ids.contains(&tab.id) && tab.visible {
                if let Some(webview) = &tab.webview {
                    webview.set_visible(false).map_err(display_error)?;
                }
                tab.visible = false;
            }
        }
        Ok(())
    }

    fn sync_active(&mut self, previous_id: u64, window: &Window) -> Result<(), String> {
        let visible_ids = self.visible_tab_ids();
        for id in &visible_ids {
            self.ensure_tab_webview(window, *id)?;
        }
        self.layout_tab_views()?;
        for tab in &mut self.tabs {
            if visible_ids.contains(&tab.id) && !tab.visible {
                tab.webview
                    .as_ref()
                    .ok_or_else(|| "A visible tab has no WebView.".to_string())?
                    .set_visible(true)
                    .map_err(display_error)?;
                tab.visible = true;
            }
        }
        if previous_id != self.active_id
            && let Some(active) = self.tabs.iter_mut().find(|tab| tab.id == self.active_id)
        {
            active.last_active = Instant::now();
        }
        self.render()?;
        for tab in &mut self.tabs {
            if !visible_ids.contains(&tab.id) && tab.visible {
                if let Some(webview) = &tab.webview {
                    webview.set_visible(false).map_err(display_error)?;
                }
                tab.visible = false;
            }
        }
        Ok(())
    }

    fn render(&self) -> Result<(), String> {
        if !self.ui_ready {
            return Ok(());
        }
        let active = self.active_tab()?;
        let now = Instant::now();
        let can_back = active
            .webview
            .as_ref()
            .and_then(|webview| webview.can_go_back().ok())
            .unwrap_or(false);
        let can_forward = active
            .webview
            .as_ref()
            .and_then(|webview| webview.can_go_forward().ok())
            .unwrap_or(false);
        let state = json!({
            "active": self.active_id,
            "url": active.url,
            "privacy": self.session_privacy.value(),
            "shield_active": self.settings.block_ads_trackers,
            "compact_mode": self.compact_mode,
            "focus_mode": self.focus_mode,
            "vertical_tabs": self.settings.vertical_tabs,
            "overlay_open": self.overlay_open,
            "sidebar_pinned": self.sidebar_pinned,
            "active_workspace": self.groups.active_workspace,
            "workspaces": self.groups.workspaces,
            "bookmark_active": self.bookmarks.iter().any(|bookmark| bookmark.url == active.url),
            "reader_mode": active.reader_mode,
            "split": self.split_view.is_some(),
            "can_back": can_back,
            "can_forward": can_forward,
            "downloads": self.downloads.iter().rev().take(50).map(|entry| json!({
                "filename": entry.filename,
                "url": entry.url,
                "status": entry.status,
            })).collect::<Vec<_>>(),
            "tabs": self.tabs.iter().map(|tab| {
                json!({
                    "id": tab.id,
                    "title": tab.title,
                    "url": tab.url,
                    "favicon": tab.favicon,
                    "hibernated": tab.webview.is_none(),
                    "workspace": tab.workspace,
                    "group": tab.group,
                    "dimmed": tab.id != self.active_id
                        && now.saturating_duration_since(tab.last_active) >= Duration::from_secs(300),
                })
            }).collect::<Vec<Value>>(),
        });
        let script = format!("window.updateState({});", state);
        self.shell.evaluate_script(&script).map_err(display_error)?;
        let more_script = format!(
            "if(window.updateMore)window.updateMore({});",
            self.more_open
        );
        self.shell
            .evaluate_script(&more_script)
            .map_err(display_error)?;
        let overlay = self.overlay_state_value(self.active_id);
        let overlay_script =
            format!("if(window.__franciumSetPanelState)window.__franciumSetPanelState({overlay});");
        self.shell
            .evaluate_script(&overlay_script)
            .map_err(display_error)?;
        if let Some(webview) = &active.webview {
            if active.is_new_tab {
                let stats = self.session_privacy.value();
                let stats_script =
                    format!("if(window.updateSessionStats)window.updateSessionStats({stats});");
                webview
                    .evaluate_script(&stats_script)
                    .map_err(display_error)?;
            }
        }
        Ok(())
    }

    fn target_bounds(&self, id: u64, bounds: ui::ContentBounds) -> ui::ViewBounds {
        match self.split_view {
            Some(split) if split.first == id => bounds.split_bounds(split.ratio, true),
            Some(split) if split.second == id => bounds.split_bounds(split.ratio, false),
            _ => bounds.view_bounds(),
        }
    }

    fn layout_tab_views(&mut self) -> Result<(), String> {
        let split = self.split_view;
        for tab in &mut self.tabs {
            let target = match split {
                Some(split) if split.first == tab.id => tab.bounds.split_bounds(split.ratio, true),
                Some(split) if split.second == tab.id => {
                    tab.bounds.split_bounds(split.ratio, false)
                }
                _ => tab.bounds.view_bounds(),
            };
            if tab.applied_bounds != Some(target) {
                if let Some(webview) = &tab.webview {
                    webview.set_bounds(target.rect()).map_err(display_error)?;
                }
                tab.applied_bounds = Some(target);
            }
        }
        Ok(())
    }

    fn visible_tab_ids(&self) -> Vec<u64> {
        if let Some(split) = self.split_view
            && let (Some(first), Some(second)) = (
                self.tabs.iter().find(|tab| tab.id == split.first),
                self.tabs.iter().find(|tab| tab.id == split.second),
            )
            && first.workspace == self.groups.active_workspace
            && second.workspace == self.groups.active_workspace
        {
            return vec![split.first, split.second];
        }
        vec![self.active_id]
    }

    fn overlay_state_value(&self, tab_id: u64) -> Value {
        let is_active = tab_id == self.active_id;
        let active = self.tabs.iter().find(|tab| tab.id == tab_id);
        let split = self.split_view.and_then(|split| {
            let side = if split.first == tab_id {
                Some("left")
            } else if split.second == tab_id {
                Some("right")
            } else {
                None
            }?;
            Some(json!({
                "side": side,
                "ratio": split.ratio,
                "left_width": (self.shell_width * split.ratio).round(),
            }))
        });
        let panel_open = is_active && (self.sidebar_pinned || !self.panel_mode.is_empty());
        let bookmarks = if is_active && self.panel_mode == "library" {
            self.bookmarks
                .iter()
                .rev()
                .take(1000)
                .map(|bookmark| {
                    json!({
                        "url": bookmark.url,
                        "title": bookmark.title,
                        "tags": bookmark.tags,
                    })
                })
                .collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        let history = if is_active && self.panel_mode == "library" {
            self.history
                .iter()
                .rev()
                .take(2000)
                .map(|entry| {
                    json!({
                        "url": entry.url,
                        "title": entry.title,
                        "visited_at": entry.visited_at,
                    })
                })
                .collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        json!({
            "active": self.active_id,
            "open": panel_open,
            "pinned": self.sidebar_pinned,
            "mode": if is_active { self.panel_mode.as_str() } else { "" },
            "focus_mode": self.focus_mode,
            "compact_mode": self.compact_mode,
            "active_workspace": self.groups.active_workspace,
            "workspaces": self.groups.workspaces,
            "tab_count": self.tabs.len(),
            "hibernated_count": self.tabs.iter().filter(|tab| tab.webview.is_none()).count(),
            "context_tab": if is_active { self.context_tab } else { None },
            "window_width": self.shell_width.max(1.0),
            "split": split.unwrap_or(Value::Null),
            "settings": settings_ui_value(&self.settings),
            "more_open": self.more_open,
            "current_url": active.map(|tab| tab.url.as_str()).unwrap_or(""),
            "current_title": active.map(|tab| tab.title.as_str()).unwrap_or(""),
            "bookmarks": bookmarks,
            "history": history,
            "downloads": self.downloads.iter().rev().take(50).map(|download| json!({
                "filename": download.filename,
                "url": download.url,
                "status": download.status,
                "path": download.path.as_ref().map(|path| path.to_string_lossy()),
            })).collect::<Vec<_>>(),
            "tabs": self.tabs.iter().map(|tab| json!({
                "id": tab.id,
                "title": tab.title,
                "url": tab.url,
                "favicon": tab.favicon,
                "hibernated": tab.webview.is_none(),
                "workspace": tab.workspace,
                "group": tab.group,
                "dimmed": tab.id != self.active_id
                    && Instant::now().saturating_duration_since(tab.last_active)
                        >= Duration::from_secs(300),
            })).collect::<Vec<_>>(),
        })
    }

    fn create_workspace(&mut self, input: &str, window: &Window) -> Result<(), String> {
        let name = validate_name(input, "workspace")?;
        if !self.groups.workspaces.contains(&name) {
            if self.groups.workspaces.len() >= 30 {
                return Err("Francium supports up to 30 workspaces.".to_string());
            }
            self.groups.workspaces.push(name.clone());
        }
        self.groups.active_workspace = name.clone();
        let tab_id = if let Some(tab) = self.tabs.iter().find(|tab| tab.workspace == name) {
            tab.id
        } else {
            self.create_tab(window, None)?
        };
        self.active_id = tab_id;
        self.split_view = None;
        self.save_groups()
    }

    fn switch_workspace(&mut self, input: &str, window: &Window) -> Result<(), String> {
        let name = validate_name(input, "workspace")?;
        if !self.groups.workspaces.contains(&name) {
            return Err(format!("Workspace '{name}' does not exist."));
        }
        self.groups.active_workspace = name.clone();
        self.split_view = None;
        self.active_id = if let Some(tab) = self.tabs.iter().find(|tab| tab.workspace == name) {
            tab.id
        } else {
            self.create_tab(window, None)?
        };
        self.save_groups()
    }

    fn hibernate_workspace(&mut self, window: &Window) -> Result<(), String> {
        let sleeping_workspace = self.groups.active_workspace.clone();
        self.split_view = None;
        let destination = if let Some(name) = self.groups.workspaces.iter().find(|name| {
            name.as_str() != sleeping_workspace
                && self
                    .tabs
                    .iter()
                    .any(|tab| tab.workspace.as_str() == name.as_str())
        }) {
            name.clone()
        } else {
            let mut index = 2;
            let mut name = "Default".to_string();
            if name == sleeping_workspace {
                loop {
                    name = format!("Workspace {index}");
                    if !self.groups.workspaces.contains(&name) {
                        break;
                    }
                    index += 1;
                }
            }
            if !self.groups.workspaces.contains(&name) {
                self.groups.workspaces.push(name.clone());
            }
            name
        };
        self.groups.active_workspace = destination.clone();
        let destination_tab =
            if let Some(tab) = self.tabs.iter().find(|tab| tab.workspace == destination) {
                tab.id
            } else {
                self.create_tab(window, None)?
            };
        self.active_id = destination_tab;
        for tab in &mut self.tabs {
            if tab.workspace == sleeping_workspace && !tab.is_new_tab {
                tab.webview = None;
                tab.visible = false;
            }
        }
        self.save_groups()?;
        self.render()
    }

    fn sleep_tab(&mut self, id: u64, window: &Window) -> Result<(), String> {
        let Some(index) = self.tabs.iter().position(|tab| tab.id == id) else {
            return Ok(());
        };
        if self.tabs[index].is_new_tab {
            return Ok(());
        }
        if id == self.active_id {
            let replacement = self
                .tabs
                .iter()
                .find(|tab| tab.id != id && tab.workspace == self.groups.active_workspace);
            let replacement_id = if let Some(tab) = replacement {
                tab.id
            } else {
                self.create_tab(window, None)?
            };
            self.active_id = replacement_id;
        }
        if self
            .split_view
            .is_some_and(|split| split.first == id || split.second == id)
        {
            self.split_view = None;
        }
        let tab = self
            .tabs
            .iter_mut()
            .find(|tab| tab.id == id)
            .ok_or_else(|| "Cannot find the tab to hibernate.".to_string())?;
        tab.webview = None;
        tab.visible = false;
        self.save_groups()
    }

    fn sleep_other_tabs(&mut self) -> Result<(), String> {
        self.split_view = None;
        for tab in &mut self.tabs {
            if tab.id != self.active_id && !tab.is_new_tab {
                tab.webview = None;
                tab.visible = false;
            }
        }
        self.save_groups()
    }

    fn close_other_tabs(&mut self) -> Result<(), String> {
        self.tabs.retain(|tab| tab.id == self.active_id);
        self.split_view = None;
        self.context_tab = None;
        self.panel_mode = "sidebar".to_string();
        self.save_groups()
    }

    fn set_tab_group(&mut self, id: u64, input: &str) -> Result<(), String> {
        let group = validate_name(input, "group")?;
        let tab = self
            .tabs
            .iter_mut()
            .find(|tab| tab.id == id)
            .ok_or_else(|| "Cannot find the tab to group.".to_string())?;
        tab.group = Some(group);
        self.panel_mode = "sidebar".to_string();
        self.context_tab = None;
        self.save_groups()
    }

    fn toggle_split(&mut self) -> Result<(), String> {
        if self.split_view.is_some() {
            return self.close_split();
        }
        let other = self
            .tabs
            .iter()
            .find(|tab| tab.id != self.active_id && tab.workspace == self.groups.active_workspace)
            .ok_or_else(|| "Open another tab in this workspace before splitting.".to_string())?;
        self.split_with(other.id)
    }

    fn split_with(&mut self, other_id: u64) -> Result<(), String> {
        if other_id == self.active_id {
            return Err("Choose a different tab for split view.".to_string());
        }
        let other = self
            .tabs
            .iter()
            .find(|tab| tab.id == other_id)
            .ok_or_else(|| "Cannot find the second split tab.".to_string())?;
        let active = self.active_tab()?;
        if other.workspace != active.workspace {
            return Err("Split view requires both tabs to be in the same workspace.".to_string());
        }
        self.split_view = Some(SplitView {
            first: self.active_id,
            second: other_id,
            ratio: self.groups.split_ratio,
        });
        self.context_tab = None;
        self.panel_mode.clear();
        self.sidebar_pinned = false;
        self.save_groups()
    }

    fn close_split(&mut self) -> Result<(), String> {
        self.split_view = None;
        self.save_groups()
    }

    fn set_split_ratio(&mut self, ratio: f64) -> Result<(), String> {
        let ratio = validate_split_ratio(ratio)?;
        self.groups.split_ratio = ratio;
        if let Some(split) = &mut self.split_view {
            split.ratio = ratio;
        }
        self.save_groups()
    }

    fn toggle_reader(&mut self) -> Result<(), String> {
        if self.active_tab()?.reader_mode {
            return self.exit_reader();
        }
        self.active_webview()?
            .evaluate_script("if(window.__franciumStartReader)window.__franciumStartReader();else window.ipc.postMessage(JSON.stringify({cmd:'reader-state',enabled:false}));")
            .map_err(display_error)
    }

    fn exit_reader(&mut self) -> Result<(), String> {
        if let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id == self.active_id) {
            tab.reader_mode = false;
        }
        self.active_webview()?.reload().map_err(display_error)
    }

    fn add_bookmark(&mut self, tags: Vec<String>) -> Result<(), String> {
        let active = self.active_tab()?;
        if active.is_new_tab || active.url.is_empty() {
            return Err("Navigate to a page before bookmarking it.".to_string());
        }
        let url = active.url.clone();
        let title = active.title.clone();
        if let Some(bookmark) = self.bookmarks.iter_mut().find(|entry| entry.url == url) {
            bookmark.title = title;
            bookmark.tags = tags;
        } else {
            if self.bookmarks.len() >= 5000 {
                self.bookmarks.remove(0);
            }
            self.bookmarks.push(Bookmark { url, title, tags });
        }
        self.save_bookmarks()
    }

    fn toggle_bookmark(&mut self, tags: Vec<String>) -> Result<(), String> {
        let url = self.active_tab()?.url.clone();
        if let Some(index) = self
            .bookmarks
            .iter()
            .position(|bookmark| bookmark.url == url)
        {
            self.bookmarks.remove(index);
            self.save_bookmarks()
        } else {
            self.add_bookmark(tags)
        }
    }

    fn remove_bookmark(&mut self, url: &str) -> Result<(), String> {
        self.bookmarks.retain(|bookmark| bookmark.url != url);
        self.save_bookmarks()
    }

    fn record_history(&mut self, id: u64) -> Result<(), String> {
        let Some(tab) = self.tabs.iter().find(|tab| tab.id == id) else {
            return Ok(());
        };
        if tab.is_new_tab || tab.url.is_empty() || tab.url.starts_with("about:") {
            return Ok(());
        }
        let url = tab.url.clone();
        let title = tab.title.clone();
        let visited_at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        if self.history.last().is_some_and(|entry| entry.url == url) {
            if let Some(entry) = self.history.last_mut() {
                entry.title = title;
                entry.visited_at = visited_at;
            }
        } else {
            self.history.push(HistoryEntry {
                url,
                title,
                visited_at,
            });
        }
        if self.history.len() > 2000 {
            let excess = self.history.len() - 2000;
            self.history.drain(0..excess);
        }
        self.save_history()
    }

    fn save_groups(&self) -> Result<(), String> {
        let assignments = self
            .tabs
            .iter()
            .map(|tab| {
                json!({
                    "url": if tab.is_new_tab { NEW_TAB_SESSION_URL } else { &tab.url },
                    "workspace": tab.workspace,
                    "group": tab.group,
                })
            })
            .collect::<Vec<_>>();
        let split_tabs = self.split_view.and_then(|split| {
            Some([
                self.tabs.iter().position(|tab| tab.id == split.first)?,
                self.tabs.iter().position(|tab| tab.id == split.second)?,
            ])
        });
        let content = serde_json::to_string_pretty(&json!({
            "workspaces": self.groups.workspaces,
            "active_workspace": self.groups.active_workspace,
            "split_ratio": self.groups.split_ratio,
            "split_tabs": split_tabs,
            "tabs": assignments,
        }))
        .map_err(|error| format!("Cannot serialize {}: {error}", self.groups_file.display()))?;
        fs::write(&self.groups_file, content)
            .map_err(|error| format!("Cannot save {}: {error}", self.groups_file.display()))
    }

    fn save_bookmarks(&self) -> Result<(), String> {
        let entries = self
            .bookmarks
            .iter()
            .map(|bookmark| {
                json!({
                    "url": bookmark.url,
                    "title": bookmark.title,
                    "tags": bookmark.tags,
                })
            })
            .collect::<Vec<_>>();
        save_json_file(&self.bookmarks_file, &json!({ "bookmarks": entries }))
    }

    fn save_history(&self) -> Result<(), String> {
        let entries = self
            .history
            .iter()
            .map(|entry| {
                json!({
                    "url": entry.url,
                    "title": entry.title,
                    "visited_at": entry.visited_at,
                })
            })
            .collect::<Vec<_>>();
        save_json_file(&self.history_file, &json!({ "entries": entries }))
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
    is_visible: bool,
    is_new_tab: bool,
    last_active: Instant,
    now: Instant,
    idle_for: Duration,
) -> bool {
    !is_active
        && !is_visible
        && !is_new_tab
        && now.saturating_duration_since(last_active) >= idle_for
}

fn push_closed_tab(stack: &mut Vec<ClosedTab>, tab: ClosedTab) {
    stack.push(tab);
    if stack.len() > 10 {
        stack.remove(0);
    }
}

fn clamp_zoom(zoom: f64) -> f64 {
    if !zoom.is_finite() {
        return 1.0;
    }
    ((zoom * 10.0).round() / 10.0).clamp(0.5, 2.0)
}

fn load_zoom(path: &Path) -> Result<BTreeMap<String, f64>, String> {
    if !path.exists() {
        return Ok(BTreeMap::new());
    }
    let content = fs::read_to_string(path)
        .map_err(|error| format!("Cannot read {}: {error}", path.display()))?;
    let value = serde_json::from_str::<Value>(&content)
        .map_err(|error| format!("Cannot parse {}: {error}", path.display()))?;
    let mut result = BTreeMap::new();
    if let Some(object) = value.as_object() {
        for (origin, zoom) in object {
            if let Some(zoom) = zoom.as_f64() {
                result.insert(origin.clone(), clamp_zoom(zoom));
            }
        }
    }
    Ok(result)
}

fn save_zoom(path: &Path, zooms: &BTreeMap<String, f64>) -> Result<(), String> {
    save_json_file(
        path,
        &serde_json::to_value(zooms).map_err(|error| error.to_string())?,
    )
}

fn load_downloads(path: &Path) -> Result<Vec<DownloadEntry>, String> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    let content = fs::read_to_string(path)
        .map_err(|error| format!("Cannot read {}: {error}", path.display()))?;
    let value = serde_json::from_str::<Value>(&content)
        .map_err(|error| format!("Cannot parse {}: {error}", path.display()))?;
    let entries = value
        .get("downloads")
        .and_then(Value::as_array)
        .ok_or_else(|| format!("downloads in {} must be an array.", path.display()))?;
    Ok(entries
        .iter()
        .filter_map(|entry| {
            Some(DownloadEntry {
                url: entry.get("url")?.as_str()?.to_string(),
                filename: entry.get("filename")?.as_str()?.to_string(),
                path: entry.get("path").and_then(Value::as_str).map(PathBuf::from),
                status: entry
                    .get("status")
                    .and_then(Value::as_str)
                    .unwrap_or("cancelled")
                    .to_string(),
            })
        })
        .take(50)
        .collect())
}

fn save_downloads(path: &Path, downloads: &[DownloadEntry]) -> Result<(), String> {
    let entries = downloads
        .iter()
        .rev()
        .take(50)
        .map(|entry| {
            json!({
                "url": entry.url,
                "filename": entry.filename,
                "path": entry.path.as_ref().map(|path| path.to_string_lossy()),
                "status": entry.status,
            })
        })
        .collect::<Vec<_>>();
    save_json_file(path, &json!({"downloads": entries}))
}

fn open_download_folder(path: &str) -> Result<(), String> {
    let path = Path::new(path);
    let folder = path.parent().unwrap_or(path);
    std::process::Command::new("explorer.exe")
        .arg(format!("/select,{path}", path = path.display()))
        .spawn()
        .map_err(|error| format!("Cannot open download folder: {error}"))?;
    let _ = folder;
    Ok(())
}

fn is_dangerous_download(filename: &str) -> bool {
    let extension = Path::new(filename)
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    matches!(
        extension.as_str(),
        "exe" | "msi" | "bat" | "cmd" | "com" | "scr" | "ps1" | "vbs" | "js" | "jar" | "reg"
    )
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
        "vertical_tabs": settings.vertical_tabs,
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
        "vertical_tabs" => {
            settings.vertical_tabs = value
                .as_bool()
                .ok_or_else(|| "vertical_tabs must be a boolean.".to_string())?;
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
        vertical_tabs: setting_bool(&value, "vertical_tabs", false)?,
    })
}

fn load_groups(path: &Path) -> Result<GroupsState, String> {
    if !path.exists() {
        return Ok(GroupsState::default());
    }
    let content = fs::read_to_string(path)
        .map_err(|error| format!("Cannot read {}: {error}", path.display()))?;
    let value = serde_json::from_str::<Value>(&content)
        .map_err(|error| format!("Cannot parse {}: {error}", path.display()))?;
    if !value.is_object() {
        return Err(format!("{} must contain a JSON object.", path.display()));
    }
    let mut groups = GroupsState::default();
    if let Some(workspaces) = value.get("workspaces") {
        let entries = workspaces
            .as_array()
            .ok_or_else(|| format!("workspaces in {} must be an array.", path.display()))?;
        groups.workspaces = entries
            .iter()
            .filter_map(Value::as_str)
            .map(|name| validate_name(name, "workspace"))
            .collect::<Result<Vec<_>, _>>()?;
        groups.workspaces.dedup();
        if groups.workspaces.is_empty() {
            groups.workspaces.push("Default".to_string());
        }
    }
    if let Some(name) = value.get("active_workspace").and_then(Value::as_str) {
        groups.active_workspace = validate_name(name, "workspace")?;
    }
    if !groups.workspaces.contains(&groups.active_workspace) {
        groups.workspaces.push(groups.active_workspace.clone());
    }
    if let Some(ratio) = value.get("split_ratio") {
        groups.split_ratio = validate_split_ratio(
            ratio
                .as_f64()
                .ok_or_else(|| format!("split_ratio in {} must be numeric.", path.display()))?,
        )?;
    }
    if let Some(indices) = value.get("split_tabs").and_then(Value::as_array)
        && indices.len() == 2
        && let (Some(first), Some(second)) = (
            indices[0]
                .as_u64()
                .and_then(|index| usize::try_from(index).ok()),
            indices[1]
                .as_u64()
                .and_then(|index| usize::try_from(index).ok()),
        )
        && first != second
    {
        groups.split_tabs = Some((first, second));
    }
    if let Some(assignments) = value.get("tabs") {
        let entries = assignments
            .as_array()
            .ok_or_else(|| format!("tabs in {} must be an array.", path.display()))?;
        for entry in entries {
            let Some(url) = entry.get("url").and_then(Value::as_str) else {
                continue;
            };
            let workspace = entry
                .get("workspace")
                .and_then(Value::as_str)
                .map(|name| validate_name(name, "workspace"))
                .transpose()?
                .unwrap_or_else(|| "Default".to_string());
            if !groups.workspaces.contains(&workspace) {
                groups.workspaces.push(workspace.clone());
            }
            let group = entry
                .get("group")
                .and_then(Value::as_str)
                .map(|name| validate_name(name, "group"))
                .transpose()?;
            groups.assignments.push(TabAssignment {
                url: url.to_string(),
                workspace,
                group,
            });
        }
    }
    Ok(groups)
}

fn load_bookmarks(path: &Path) -> Result<Vec<Bookmark>, String> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    let content = fs::read_to_string(path)
        .map_err(|error| format!("Cannot read {}: {error}", path.display()))?;
    let value = serde_json::from_str::<Value>(&content)
        .map_err(|error| format!("Cannot parse {}: {error}", path.display()))?;
    let entries = value
        .get("bookmarks")
        .and_then(Value::as_array)
        .ok_or_else(|| format!("bookmarks in {} must be an array.", path.display()))?;
    Ok(entries
        .iter()
        .filter_map(|entry| {
            let url = entry.get("url")?.as_str()?.to_string();
            let title = entry
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let tags = entry
                .get("tags")
                .and_then(Value::as_array)
                .map(|tags| {
                    tags.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default();
            Some(Bookmark { url, title, tags })
        })
        .take(5000)
        .collect())
}

fn load_history(path: &Path) -> Result<Vec<HistoryEntry>, String> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    let content = fs::read_to_string(path)
        .map_err(|error| format!("Cannot read {}: {error}", path.display()))?;
    let value = serde_json::from_str::<Value>(&content)
        .map_err(|error| format!("Cannot parse {}: {error}", path.display()))?;
    let entries = value
        .get("entries")
        .and_then(Value::as_array)
        .ok_or_else(|| format!("entries in {} must be an array.", path.display()))?;
    Ok(entries
        .iter()
        .filter_map(|entry| {
            Some(HistoryEntry {
                url: entry.get("url")?.as_str()?.to_string(),
                title: entry
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                visited_at: entry
                    .get("visited_at")
                    .and_then(Value::as_u64)
                    .unwrap_or_default(),
            })
        })
        .skip(entries.len().saturating_sub(2000))
        .collect())
}

fn save_json_file(path: &Path, value: &Value) -> Result<(), String> {
    let content = serde_json::to_string_pretty(value)
        .map_err(|error| format!("Cannot serialize {}: {error}", path.display()))?;
    fs::write(path, content).map_err(|error| format!("Cannot save {}: {error}", path.display()))
}

fn append_ui_log(path: &Path, message: &str) -> Result<(), String> {
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|error| format!("Cannot open {}: {error}", path.display()))?;
    writeln!(file, "{message}").map_err(|error| format!("Cannot write {}: {error}", path.display()))
}

fn validate_name(input: &str, kind: &str) -> Result<String, String> {
    let name = input.trim();
    if name.is_empty() || name.chars().count() > 48 || name.chars().any(char::is_control) {
        return Err(format!("{kind} names must be 1–48 printable characters."));
    }
    Ok(name.to_string())
}

fn validate_split_ratio(ratio: f64) -> Result<f64, String> {
    if ratio.is_finite() && (0.25..=0.75).contains(&ratio) {
        Ok(ratio)
    } else {
        Err("Split ratio must be between 0.25 and 0.75.".to_string())
    }
}

fn parse_tags(value: &Value) -> Vec<String> {
    let Some(tags) = value.as_array() else {
        return Vec::new();
    };
    let mut result = Vec::new();
    for tag in tags.iter().filter_map(Value::as_str) {
        let tag = tag.trim();
        if !tag.is_empty()
            && tag.chars().count() <= 32
            && !tag.chars().any(char::is_control)
            && !result.iter().any(|existing| existing == tag)
        {
            result.push(tag.to_string());
        }
        if result.len() == 20 {
            break;
        }
    }
    result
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
        "vertical_tabs": settings.vertical_tabs,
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

fn set_shell_z_order(shell: &WebView, top: bool) -> Result<(), String> {
    let hwnd = shell.hwnd().0 as isize;
    let insert_after = shell_z_order_insert_after(top);
    let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW;
    let result = unsafe { SetWindowPos(hwnd, insert_after, 0, 0, 0, 0, flags) };
    if result == 0 {
        return Err("Cannot change the toolbar WebView Z-order.".to_string());
    }

    Ok(())
}

fn shell_z_order_insert_after(top: bool) -> isize {
    if top { HWND_TOP } else { HWND_BOTTOM }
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
            false,
            last_active,
            now,
            idle_for
        ));
        assert!(!should_hibernate_tab(
            true,
            false,
            false,
            last_active,
            now,
            idle_for
        ));
        assert!(!should_hibernate_tab(
            false,
            false,
            true,
            last_active,
            now,
            idle_for
        ));
        assert!(!should_hibernate_tab(
            false,
            true,
            false,
            last_active,
            now,
            idle_for
        ));
        assert!(!should_hibernate_tab(
            false, false, false, now, now, idle_for
        ));
    }

    #[test]
    fn split_ratio_validation_rejects_nonfinite_and_out_of_range_values() {
        assert_eq!(validate_split_ratio(0.25).unwrap(), 0.25);
        assert_eq!(validate_split_ratio(0.75).unwrap(), 0.75);
        assert!(validate_split_ratio(0.1).is_err());
        assert!(validate_split_ratio(0.9).is_err());
        assert!(validate_split_ratio(f64::NAN).is_err());
    }

    #[test]
    fn closed_tab_ring_buffer_keeps_last_ten() {
        let mut stack = Vec::new();
        for index in 0..12 {
            push_closed_tab(
                &mut stack,
                ClosedTab {
                    url: format!("https://example.test/{index}"),
                    title: String::new(),
                    workspace: "Default".to_string(),
                    index,
                },
            );
        }
        assert_eq!(stack.len(), 10);
        assert_eq!(stack.first().unwrap().index, 2);
        assert_eq!(stack.last().unwrap().index, 11);
    }

    #[test]
    fn zoom_steps_clamp_and_round() {
        assert_eq!(clamp_zoom(1.0 + 0.1), 1.1);
        assert_eq!(clamp_zoom(2.5), 2.0);
        assert_eq!(clamp_zoom(0.1), 0.5);
        assert_eq!(clamp_zoom(f64::NAN), 1.0);
    }

    #[test]
    fn download_extension_check_is_case_insensitive_and_conservative() {
        assert!(is_dangerous_download("setup.EXE"));
        assert!(is_dangerous_download("script.ps1"));
        assert!(!is_dangerous_download("document.pdf"));
        assert!(!is_dangerous_download("archive.exe.zip"));
    }

    #[test]
    fn eruda_vendor_is_local_and_has_a_toggleable_init() {
        assert!(ERUDA_SCRIPT.contains("eruda"));
        assert!(!ERUDA_SCRIPT.contains("https://cdn"));
        assert!(ERUDA_SCRIPT.len() > 100_000);
    }

    #[test]
    fn groups_restore_workspace_and_split_metadata() {
        let path =
            std::env::temp_dir().join(format!("francium-groups-{}.json", std::process::id()));
        fs::write(
            &path,
            json!({
                "workspaces": ["Default", "Research"],
                "active_workspace": "Research",
                "split_ratio": 0.4,
                "split_tabs": [0, 1],
                "tabs": [
                    {"url": "https://example.com", "workspace": "Research", "group": "Docs"},
                    {"url": "francium://newtab", "workspace": "Research", "group": null}
                ]
            })
            .to_string(),
        )
        .unwrap();
        let groups = load_groups(&path).unwrap();
        fs::remove_file(path).unwrap();
        assert_eq!(groups.active_workspace, "Research");
        assert_eq!(groups.split_ratio, 0.4);
        assert_eq!(groups.split_tabs, Some((0, 1)));
        assert_eq!(groups.assignments[0].workspace, "Research");
        assert_eq!(groups.assignments[0].group.as_deref(), Some("Docs"));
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
        assert_eq!(settings_ui_value(&defaults)["vertical_tabs"], false);
        let updated = updated_settings(&defaults, "vertical_tabs", &json!(true)).unwrap();
        assert!(updated.vertical_tabs);
    }

    #[test]
    fn vertical_tabs_setting_serializes_and_loads() {
        let path =
            std::env::temp_dir().join(format!("francium-settings-{}.json", std::process::id()));
        let settings = Settings {
            vertical_tabs: true,
            ..Settings::default()
        };
        save_settings(&path, &settings).unwrap();
        let loaded = load_settings(&path).unwrap();
        fs::remove_file(path).unwrap();
        assert!(loaded.vertical_tabs);
    }

    #[test]
    fn panel_commands_open_the_expected_toolbar_state() {
        let initial = PanelCommandState {
            overlay_open: false,
            panel_mode: String::new(),
            sidebar_pinned: false,
            more_open: false,
        };
        let settings = panel_command_state("settings", initial.clone()).unwrap();
        assert!(settings.overlay_open);
        assert_eq!(settings.panel_mode, "settings");
        let downloads = panel_command_state("downloads-open", initial.clone()).unwrap();
        assert!(downloads.overlay_open);
        assert_eq!(downloads.panel_mode, "downloads");
        let sidebar = panel_command_state("sidebar-toggle", initial.clone()).unwrap();
        assert!(sidebar.overlay_open);
        assert_eq!(sidebar.panel_mode, "sidebar");
        assert!(sidebar.sidebar_pinned);
        let more = panel_command_state("more", initial).unwrap();
        assert!(more.more_open);
        assert!(!more.overlay_open);
    }

    #[test]
    fn shell_z_order_uses_top_for_overlay_and_bottom_for_normal_state() {
        assert_eq!(shell_z_order_insert_after(true), HWND_TOP);
        assert_eq!(shell_z_order_insert_after(false), HWND_BOTTOM);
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
