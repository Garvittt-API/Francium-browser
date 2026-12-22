use std::collections::{BTreeMap, VecDeque};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};
use tao::event_loop::EventLoopProxy;
use tao::window::Window;
use url::Url;
use wry::{
    PageLoadEvent, WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows, WebViewExtWindows,
};

use crate::downloads::{self, DownloadEntry};
use crate::native::{self, PermissionRequests, ScriptId, Transfers};
use crate::permissions::Permissions;
use crate::shields::{ShieldExceptions, web_origin};
use crate::ui::{self, LayoutMode};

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

#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateRoundRectRgn(
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
        ellipse_width: i32,
        ellipse_height: i32,
    ) -> isize;
    fn DeleteObject(object: isize) -> i32;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn SetWindowRgn(hwnd: isize, region: isize, redraw: i32) -> i32;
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
    /// IPC from the trusted toolbar WebView.
    Ui(String),
    /// IPC from a content tab. Treated as untrusted; see `handle_page`.
    Page(u64, String),
    UiReady,
    PageUrl(u64, String),
    PageTitle(u64, String),
    UpgradeHttp(u64, String),
    BlockHttp(u64, String),
    DownloadStarted(u64, DownloadEntry),
    /// Download id, bytes received, total bytes (zero if unknown).
    DownloadProgress(u64, u64, u64),
    /// Download id, final status, bytes received.
    DownloadEnded(u64, &'static str, u64),
    /// Ask a kept download whether it has finished.
    CheckDownload(u64),
    PermissionAsked {
        request: u64,
        tab: u64,
        url: String,
        name: &'static str,
    },
    /// A navigation failed and the error page was shown.
    LoadFailed(i32),
}

/// A question shown in the toolbar overlay. Dismissing it gives the safe
/// answer: discard the file, or deny the permission this once.
struct Prompt {
    key: u64,
    question: Question,
}

enum Question {
    Download(u64),
    Permission {
        request: u64,
        tab: u64,
        origin: String,
        name: &'static str,
    },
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
    region: Option<WindowRegion>,
    visible: bool,
    blocked_http: Option<String>,
    last_active: Instant,
    privacy: PrivacyStats,
    webview: Option<WebView>,
    /// The document-created script that carries later shield exceptions.
    exception_script: ScriptId,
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

/// Every WebView shares one context, so they must all use identical browser arguments.
fn webview_builder(context: &mut WebContext) -> WebViewBuilder<'_> {
    let builder = WebViewBuilder::new_with_web_context(context);
    // Test builds only (`--features smoke-test`): lets scripts/ui-smoke.ps1 inspect the UI.
    #[cfg(feature = "smoke-test")]
    let builder = match std::env::var("FRANCIUM_SMOKE_PORT") {
        // The first two switches are wry's defaults, which this call would otherwise replace.
        Ok(port) => builder.with_additional_browser_args(format!(
            "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection \
             --autoplay-policy=no-user-gesture-required --use-fake-device-for-media-stream \
             --remote-debugging-port={port}"
        )),
        Err(_) => builder,
    };
    builder
}

pub struct Browser {
    proxy: EventLoopProxy<AppEvent>,
    web_context: WebContext,
    shell: WebView,
    shell_bounds: Option<ui::ViewBounds>,
    /// Logical client size at the last layout pass.
    client_size: (f64, f64),
    find_open: bool,
    ui_ready: bool,
    compact_mode: bool,
    sidebar_collapsed: bool,
    panel: PanelCommandState,
    context_tab: Option<u64>,
    /// Toolbar scripts to run after the next state push (focus requests etc).
    pending_scripts: Vec<String>,
    focus_page: bool,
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
    transfers: Transfers,
    /// WebViews of closed tabs that are kept until their downloads finish.
    retired: Vec<(u64, WebView)>,
    exceptions_file: PathBuf,
    exceptions: ShieldExceptions,
    permissions_file: PathBuf,
    permissions: Permissions,
    permission_requests: PermissionRequests,
    prompts: VecDeque<Prompt>,
    last_prompt: u64,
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
    layout_mode: LayoutMode,
    glass_ui: bool,
}

impl Settings {
    /// `vertical_tabs` predates `layout_mode`; either one docks the sidebar
    /// unless the slim rail is selected.
    fn effective_layout(&self) -> LayoutMode {
        match self.layout_mode {
            LayoutMode::Rail => LayoutMode::Rail,
            LayoutMode::Sidebar => LayoutMode::Sidebar,
            LayoutMode::Topbar if self.vertical_tabs => LayoutMode::Sidebar,
            LayoutMode::Topbar => LayoutMode::Topbar,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
struct PanelCommandState {
    overlay_open: bool,
    panel_mode: String,
    sidebar_pinned: bool,
    more_open: bool,
}

impl PanelCommandState {
    /// Whether the toolbar WebView must cover the pages.
    fn is_overlay(&self) -> bool {
        self.overlay_open || self.more_open
    }

    fn name(&self) -> &str {
        if self.more_open {
            "more"
        } else {
            &self.panel_mode
        }
    }

    fn open(mode: &str) -> Self {
        Self {
            overlay_open: true,
            panel_mode: mode.to_string(),
            sidebar_pinned: mode == "sidebar",
            more_open: false,
        }
    }
}

/// Pure panel transition. Running the command of the panel that is already
/// open closes it; any other panel command switches to that panel.
fn panel_command_state(command: &str, current: PanelCommandState) -> Option<PanelCommandState> {
    let mode = match command {
        "settings" => "settings",
        "downloads-open" => "downloads",
        "sidebar-toggle" => "sidebar",
        "shield-open" => "shield",
        "bookmarks-open" => "bookmarks",
        "command-open" => "command",
        "more" => {
            return Some(PanelCommandState {
                more_open: !current.more_open,
                ..PanelCommandState::default()
            });
        }
        "overlay-close" => return Some(PanelCommandState::default()),
        _ => return None,
    };
    Some(if current.panel_mode == mode {
        PanelCommandState::default()
    } else {
        PanelCommandState::open(mode)
    })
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
            layout_mode: LayoutMode::Topbar,
            glass_ui: false,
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
        let exceptions_file = data_directory.join("exceptions.json");
        let exceptions = ShieldExceptions::from_value(&load_optional_json(&exceptions_file));
        let permissions_file = data_directory.join("permissions.json");
        let permissions = Permissions::from_value(&load_optional_json(&permissions_file));
        let downloads = downloads::load(&downloads_file)?;
        let transfers =
            Transfers::starting_after(downloads.last().map_or(0, |download| download.id));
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
        let initial_bounds = ui::shell_bounds(window, settings.effective_layout(), false, false);
        let shell = webview_builder(&mut web_context)
            .with_html(ui::toolbar_html())
            .with_bounds(initial_bounds.rect())
            .with_transparent(true)
            .with_browser_accelerator_keys(false)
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
            shell_bounds: Some(initial_bounds),
            client_size: (ui::logical_width(window), ui::logical_height(window)),
            find_open: false,
            ui_ready: false,
            compact_mode: false,
            sidebar_collapsed: false,
            panel: PanelCommandState::default(),
            context_tab: None,
            pending_scripts: Vec::new(),
            focus_page: false,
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
            downloads_file,
            downloads,
            transfers,
            retired: Vec::new(),
            exceptions_file,
            exceptions,
            permissions_file,
            permissions,
            permission_requests: PermissionRequests::default(),
            prompts: VecDeque::new(),
            last_prompt: 0,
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
        browser.apply_layout(window)?;
        browser.save_groups()?;
        Ok(browser)
    }

    pub fn handle_event(&mut self, event: AppEvent, window: &Window) -> Result<(), String> {
        match event {
            AppEvent::Ui(message) => {
                // A failed user action is reported inside the toolbar rather
                // than through a modal dialog.
                if let Err(error) = self.handle_ui(&message, window) {
                    append_ui_log(&self.ui_log_file, &format!("error:{error}"))?;
                    self.notify(&error)?;
                }
            }
            AppEvent::Page(id, message) => {
                if let Err(error) = self.handle_page(id, &message, window) {
                    append_ui_log(&self.ui_log_file, &format!("page-error:{error}"))?;
                }
            }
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
                        // Two pages with the same title raise no title event.
                        if tab.title == "Loading..."
                            && let Some(webview) = &tab.webview
                        {
                            let title = native::document_title(webview);
                            if !title.is_empty() {
                                tab.title = title;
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
                }
                self.record_history(id)?;
                self.render()?;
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
            AppEvent::DownloadStarted(tab, entry) => self.download_started(tab, entry)?,
            AppEvent::DownloadProgress(id, received, total) => {
                if let Some(entry) = self.downloads.iter_mut().find(|entry| entry.id == id) {
                    entry.received = received;
                    entry.total = total;
                    self.render()?;
                }
            }
            AppEvent::DownloadEnded(id, status, received) => {
                self.download_ended(id, status, received)?;
            }
            AppEvent::CheckDownload(id) => {
                if let Some((status, received)) = self.transfers.outcome(id) {
                    self.download_ended(id, status, received)?;
                } else if self
                    .downloads
                    .iter()
                    .any(|entry| entry.id == id && entry.is_active())
                {
                    self.check_download_later(id);
                }
            }
            AppEvent::PermissionAsked {
                request,
                tab,
                url,
                name,
            } => self.permission_asked(request, tab, &url, name)?,
            AppEvent::LoadFailed(status) => {
                append_ui_log(&self.ui_log_file, &format!("load-failed:{status}"))?;
            }
        }
        Ok(())
    }

    fn notify(&self, message: &str) -> Result<(), String> {
        if self.ui_ready {
            self.shell
                .evaluate_script(&format!(
                    "if(window.showNotice)window.showNotice({});",
                    json!(message)
                ))
                .map_err(display_error)?;
        }
        Ok(())
    }

    fn layout(&self) -> LayoutMode {
        match self.settings.effective_layout() {
            LayoutMode::Sidebar if self.sidebar_collapsed || self.compact_mode => {
                LayoutMode::Topbar
            }
            layout => layout,
        }
    }

    /// The only place that sizes and stacks WebViews.
    ///
    /// wry creates every child WebView at `HWND_TOP`, so this must run after
    /// any command that may have created one, or a new or re-hydrated tab would
    /// cover an open overlay.
    fn apply_layout(&mut self, window: &Window) -> Result<(), String> {
        let layout = self.layout();
        let content = ui::bounds(window, layout, self.find_open);
        for tab in &mut self.tabs {
            tab.bounds = content;
        }
        self.layout_tab_views()?;
        self.shape_tab_views(layout, window.scale_factor())?;
        self.client_size = (ui::logical_width(window), ui::logical_height(window));
        self.apply_shell()
    }

    /// Sizes and stacks the toolbar. Separate so that questions raised by a
    /// page, which arrive without a window at hand, can still be shown.
    fn apply_shell(&mut self) -> Result<(), String> {
        let layout = self.layout();
        let overlay = self.panel.is_overlay();
        let (width, height) = self.client_size;
        let target = ui::layout_shell_bounds(width, height, layout, overlay, self.find_open);
        if self.shell_bounds != Some(target) {
            self.shell
                .set_bounds(target.rect())
                .map_err(display_error)?;
            self.shell_bounds = Some(target);
        }
        set_shell_z_order(&self.shell, overlay)
    }

    /// The slim rail shows the page as a rounded frame. CSS cannot round a
    /// native child window, so each page window is clipped with a region.
    fn shape_tab_views(&mut self, layout: LayoutMode, scale: f64) -> Result<(), String> {
        let split = self.split_view;
        for tab in &mut self.tabs {
            let Some(webview) = &tab.webview else {
                tab.region = None;
                continue;
            };
            let hwnd = webview.hwnd().0 as isize;
            let wanted = (layout == LayoutMode::Rail).then(|| {
                let bounds = match split {
                    Some(split) if split.first == tab.id => {
                        tab.bounds.split_bounds(split.ratio, true)
                    }
                    Some(split) if split.second == tab.id => {
                        tab.bounds.split_bounds(split.ratio, false)
                    }
                    _ => tab.bounds.view_bounds(),
                };
                let (width, height) = bounds.size();
                WindowRegion {
                    hwnd,
                    width: (width * scale).round() as i32,
                    height: (height * scale).round() as i32,
                    diameter: (ui::FRAME_RADIUS * 2.0 * scale).round() as i32,
                }
            });
            // A re-created WebView has a new handle and starts unclipped.
            if tab.region.is_some_and(|region| region.hwnd != hwnd) {
                tab.region = None;
            }
            if tab.region != wanted {
                set_window_region(hwnd, wanted)?;
                tab.region = wanted;
            }
        }
        Ok(())
    }

    pub fn resize(&mut self, window: &Window) -> Result<(), String> {
        self.apply_layout(window)?;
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
            if !self.transfers.is_busy(tab.id)
                && should_hibernate_tab(
                    tab.id == self.active_id,
                    tab.visible,
                    tab.is_new_tab,
                    tab.last_active,
                    now,
                    idle_for,
                )
                && tab.webview.take().is_some()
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
        downloads::save(&self.downloads_file, &self.downloads)
    }

    fn download_started(&mut self, tab: u64, entry: DownloadEntry) -> Result<(), String> {
        if entry.status == downloads::PENDING {
            self.ask(Question::Download(entry.id));
        }
        self.downloads.push(entry);
        downloads::trim(&mut self.downloads);
        self.save_downloads()?;

        // The navigation became a download, so no page is going to arrive.
        if let Some(tab) = self.tabs.iter_mut().find(|item| item.id == tab)
            && tab.title == "Loading..."
            && let Some(webview) = &tab.webview
        {
            let url = webview.url().unwrap_or_default();
            if web_origin(&url).is_some() {
                let title = native::document_title(webview);
                tab.title = if title.is_empty() { url.clone() } else { title };
                tab.url = url;
            } else {
                webview
                    .load_html(&ui::newtab_html())
                    .map_err(display_error)?;
                tab.url.clear();
                tab.title = "New tab".to_string();
                tab.is_new_tab = true;
                tab.favicon = ui::newtab_favicon().to_string();
            }
        }
        self.present_prompt()?;
        self.render()
    }

    fn download_ended(&mut self, id: u64, status: &str, received: u64) -> Result<(), String> {
        self.transfers.finish(id);
        let transfers = self.transfers.clone();
        self.retired.retain(|(tab, _)| transfers.is_busy(*tab));
        let Some(entry) = self
            .downloads
            .iter_mut()
            .find(|entry| entry.id == id && entry.is_active())
        else {
            return Ok(());
        };
        entry.status = status.to_string();
        entry.received = received;
        self.save_downloads()?;
        // A question about a transfer that is over has nothing left to decide.
        if status != downloads::DONE {
            let shown = self.prompts.front().map(|prompt| prompt.key);
            self.prompts.retain(
                |prompt| !matches!(prompt.question, Question::Download(other) if other == id),
            );
            if self.panel.name() == "prompt" && shown != self.prompts.front().map(|p| p.key) {
                self.close_panel();
                self.present_prompt()?;
                self.apply_shell()?;
            }
        }
        self.render()
    }

    fn check_download_later(&self, id: u64) {
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(500));
            let _ = proxy.send_event(AppEvent::CheckDownload(id));
        });
    }

    fn permission_asked(
        &mut self,
        request: u64,
        tab: u64,
        url: &str,
        name: &'static str,
    ) -> Result<(), String> {
        let Some(origin) = web_origin(url) else {
            return self.permission_requests.answer(request, false);
        };
        if let Some(allow) = self.permissions.decision(name, &origin) {
            return self.permission_requests.answer(request, allow);
        }
        self.ask(Question::Permission {
            request,
            tab,
            origin,
            name,
        });
        self.present_prompt()?;
        self.render()
    }

    fn ask(&mut self, question: Question) {
        self.last_prompt += 1;
        self.prompts.push_back(Prompt {
            key: self.last_prompt,
            question,
        });
    }

    /// Shows the oldest open question once no other panel is in the way.
    fn present_prompt(&mut self) -> Result<(), String> {
        if self.prompts.is_empty() || !self.panel.name().is_empty() {
            return Ok(());
        }
        self.panel = PanelCommandState::open("prompt");
        self.apply_shell()?;
        self.shell.focus().map_err(display_error)
    }

    /// Answers the question on screen. `choice` is one of the card's buttons;
    /// anything else is the safe answer.
    fn answer_prompt(&mut self, choice: &str) -> Result<(), String> {
        let Some(prompt) = self.prompts.pop_front() else {
            return Ok(());
        };
        match prompt.question {
            Question::Download(id) => {
                let keep = choice == "keep";
                if let Some(entry) = self.downloads.iter_mut().find(|entry| entry.id == id)
                    && entry.status == downloads::PENDING
                {
                    entry.status = if keep {
                        downloads::DOWNLOADING
                    } else {
                        downloads::DISCARDED
                    }
                    .to_string();
                    if !keep {
                        entry.path = None;
                    }
                }
                self.transfers.answer(id, keep)?;
                if keep {
                    self.check_download_later(id);
                }
                self.save_downloads()?;
            }
            Question::Permission {
                request,
                origin,
                name,
                ..
            } => {
                let allow = matches!(choice, "once" | "site");
                if matches!(choice, "site" | "block") {
                    self.permissions.remember(name, &origin, allow);
                    save_json_file(&self.permissions_file, &self.permissions.to_value())?;
                }
                self.permission_requests.answer(request, allow)?;
            }
        }
        Ok(())
    }

    fn prompt_value(&self) -> Value {
        let Some(prompt) = self.prompts.front() else {
            return Value::Null;
        };
        match &prompt.question {
            Question::Download(id) => {
                let download = self.downloads.iter().find(|entry| entry.id == *id);
                json!({
                    "key": prompt.key,
                    "type": "download",
                    "filename": download.map(|entry| entry.filename.as_str()),
                    "url": download.map(|entry| entry.url.as_str()),
                })
            }
            Question::Permission { origin, name, .. } => json!({
                "key": prompt.key,
                "type": "permission",
                "origin": origin,
                "name": name,
            }),
        }
    }

    /// Drops a tab's WebView, keeping it hidden while it is still downloading.
    fn release_webview(&mut self, id: u64) -> Result<(), String> {
        let denied: Vec<u64> = self
            .prompts
            .iter()
            .filter_map(|prompt| match prompt.question {
                Question::Permission { request, tab, .. } if tab == id => Some(request),
                _ => None,
            })
            .collect();
        self.prompts.retain(
            |prompt| !matches!(prompt.question, Question::Permission { tab, .. } if tab == id),
        );
        for request in denied {
            self.permission_requests.answer(request, false)?;
        }
        let webview = self
            .tabs
            .iter_mut()
            .find(|tab| tab.id == id)
            .and_then(|tab| tab.webview.take());
        if let Some(webview) = webview
            && self.transfers.is_busy(id)
        {
            webview.set_visible(false).map_err(display_error)?;
            webview.load_url("about:blank").map_err(display_error)?;
            self.retired.push((id, webview));
        }
        Ok(())
    }

    fn set_site_exception(&mut self, origin: &str, enabled: bool) -> Result<(), String> {
        let origin = web_origin(origin)
            .ok_or_else(|| "Only web sites can have a shield exception.".to_string())?;
        let mut exceptions = self.exceptions.clone();
        exceptions.set(&origin, enabled);
        save_json_file(&self.exceptions_file, &exceptions.to_value())?;
        self.exceptions = exceptions;

        let script = format!(
            "if(window.__franciumSetExceptions)window.__franciumSetExceptions({});",
            json!(self.exceptions.origins())
        );
        for tab in &self.tabs {
            if let Some(webview) = &tab.webview {
                webview.evaluate_script(&script).map_err(display_error)?;
                native::replace_document_script(webview, &script, &tab.exception_script)?;
            }
        }
        Ok(())
    }

    fn close_panel(&mut self) {
        self.panel = PanelCommandState::default();
        self.context_tab = None;
    }

    fn toggle_panel(&mut self, command: &str) -> Result<(), String> {
        self.panel = panel_command_state(command, self.panel.clone())
            .ok_or_else(|| format!("Unknown panel command: {command}"))?;
        self.context_tab = None;
        Ok(())
    }

    fn toggle_sidebar(&mut self) -> Result<(), String> {
        if self.settings.effective_layout() == LayoutMode::Sidebar && !self.compact_mode {
            self.sidebar_collapsed = !self.sidebar_collapsed;
            self.close_panel();
            return Ok(());
        }
        self.toggle_panel("sidebar-toggle")
    }

    fn focus_address(&mut self) {
        self.close_panel();
        self.pending_scripts
            .push("if(window.franciumFocusAddress)window.franciumFocusAddress();".to_string());
    }

    fn search_tabs(&mut self) {
        if self.layout() == LayoutMode::Sidebar {
            self.close_panel();
        } else {
            self.panel = PanelCommandState::open("sidebar");
        }
        self.pending_scripts
            .push("if(window.franciumFocusTabSearch)window.franciumFocusTabSearch();".to_string());
    }

    fn update_setting(&mut self, key: &Value, value: &Value) -> Result<(), String> {
        let key = key
            .as_str()
            .ok_or_else(|| "Setting name must be a string.".to_string())?;
        let settings = updated_settings(&self.settings, key, value)?;
        save_settings(&self.settings_file, &settings)?;
        if settings.effective_layout() != self.settings.effective_layout() {
            self.sidebar_collapsed = false;
        }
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
        Ok(())
    }

    /// Keyboard shortcuts received by the parent window itself.
    pub fn hotkey(&mut self, command: &str, window: &Window) -> Result<(), String> {
        if let Err(error) = self.dispatch(command, &Value::Null, window) {
            append_ui_log(&self.ui_log_file, &format!("error:{error}"))?;
            self.notify(&error)?;
        }
        Ok(())
    }

    fn handle_ui(&mut self, raw: &str, window: &Window) -> Result<(), String> {
        let message = ui::command(raw).ok_or_else(|| "Invalid toolbar message.".to_string())?;
        let command = message["cmd"].as_str().unwrap_or_default();
        if command == "ui-log" {
            let entry = message["message"].as_str().unwrap_or_default();
            return append_ui_log(&self.ui_log_file, &sanitize_log_entry(entry));
        }
        self.dispatch(command, &message, window)
    }

    /// Messages from web pages. Only the handful of commands the injected
    /// scripts need are honoured, so a site cannot change settings, read local
    /// state, or open paths through `window.ipc`.
    fn handle_page(&mut self, id: u64, raw: &str, window: &Window) -> Result<(), String> {
        let Some(message) = ui::command(raw) else {
            return Ok(());
        };
        let command = message["cmd"].as_str().unwrap_or_default();
        if !self.tabs.iter().any(|tab| tab.id == id) {
            return Ok(());
        }
        let is_active = id == self.active_id;
        match command {
            "privacy" => {
                if let Some(kind) = message["kind"].as_str() {
                    let domain = message["domain"].as_str().and_then(normalize_domain);
                    if let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id == id) {
                        tab.privacy.record(kind, domain.as_deref());
                        self.session_privacy.record(kind, domain.as_deref());
                        self.render()?;
                    }
                }
            }
            "favicon" => {
                let value = message["value"].as_str().unwrap_or_default().to_string();
                if let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id == id) {
                    tab.favicon = value;
                    self.render()?;
                }
            }
            "reader-state" => {
                if let Some(enabled) = message["enabled"].as_bool()
                    && let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id == id)
                {
                    tab.reader_mode = enabled;
                    self.render()?;
                }
            }
            "reader-exit" if is_active => self.dispatch("reader-exit", &message, window)?,
            "navigate" if is_active => self.dispatch("navigate", &message, window)?,
            "navigate-new-tab" => {
                let url = message["value"].as_str().unwrap_or_default();
                if url.starts_with("https://") || url.starts_with("http://") {
                    self.dispatch("navigate-new-tab", &message, window)?;
                }
            }
            "shortcut" if is_active => {
                let shortcut = message["command"].as_str().unwrap_or_default();
                if is_page_shortcut(shortcut) {
                    self.dispatch(shortcut, &Value::Null, window)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn dispatch(&mut self, command: &str, message: &Value, window: &Window) -> Result<(), String> {
        let previous_id = self.active_id;
        let had_overlay = self.panel.is_overlay();
        let asked = (self.panel.name() == "prompt")
            .then(|| self.prompts.front().map(|prompt| prompt.key))
            .flatten();
        let mut result = self.execute(command, message, window);
        // Leaving the question unanswered in any way gives the safe answer.
        if asked.is_some()
            && self.panel.name() != "prompt"
            && asked == self.prompts.front().map(|prompt| prompt.key)
        {
            result = result.and(self.answer_prompt("dismiss"));
        }
        if self.panel.name() == "prompt" && self.prompts.is_empty() {
            self.close_panel();
        }
        self.present_prompt()?;
        // Always re-sync, so a failed command cannot leave the layout stale.
        self.sync_active(previous_id, window)?;
        if !had_overlay && self.panel.is_overlay() {
            // Give the toolbar keyboard focus so Escape closes the overlay.
            self.shell.focus().map_err(display_error)?;
        }
        if !self.pending_scripts.is_empty() {
            self.shell.focus().map_err(display_error)?;
            for script in std::mem::take(&mut self.pending_scripts) {
                self.shell.evaluate_script(&script).map_err(display_error)?;
            }
        } else if std::mem::take(&mut self.focus_page)
            && !self.panel.is_overlay()
            && let Ok(webview) = self.active_webview()
        {
            webview.focus().map_err(display_error)?;
        }
        self.focus_page = false;
        result
    }

    fn execute(&mut self, command: &str, message: &Value, window: &Window) -> Result<(), String> {
        let text = |key: &str| message[key].as_str().unwrap_or_default().to_string();
        let tab_id = message["id"].as_u64();
        // Leaving the current page view dismisses whatever panel is open.
        if matches!(
            command,
            "new"
                | "switch"
                | "navigate"
                | "back"
                | "forward"
                | "reload"
                | "home"
                | "next"
                | "undo-close"
                | "reader"
                | "reader-toggle"
                | "split-toggle"
                | "split-with"
                | "focus-mode"
                | "focus-toggle"
                | "devtools"
                | "print"
                | "tab-sleep"
                | "tab-group"
                | "tab-close-others"
        ) {
            self.close_panel();
        }
        match command {
            "ui-ready" => self.ui_ready = true,
            "new" => self.new_tab(window)?,
            "switch" => {
                if let Some(id) = tab_id {
                    self.switch_tab(id)?;
                    self.focus_page = true;
                }
            }
            "close" => {
                if let Some(id) = tab_id {
                    self.close_tab(id, window)?;
                }
            }
            "close-active" => self.close_tab(self.active_id, window)?,
            "navigate" => {
                self.navigate(&text("value"))?;
                self.focus_page = true;
            }
            "navigate-new-tab" => {
                self.active_id = self.create_tab(window, Some(text("value")))?;
                self.save_groups()?;
            }
            "back" => self.back()?,
            "forward" => self.forward()?,
            "reload" => self.reload()?,
            "home" => self.home()?,
            "next" => self.next_tab()?,
            "undo-close" => self.undo_close(window)?,
            "overlay-open" => {
                let panel = message["panel"].as_str().unwrap_or("sidebar");
                if matches!(
                    panel,
                    "settings" | "downloads" | "sidebar" | "shield" | "bookmarks" | "command"
                ) {
                    self.panel = PanelCommandState::open(panel);
                }
            }
            "overlay-close" => {
                self.close_panel();
                self.focus_page = !message["keep_focus"].as_bool().unwrap_or(false);
            }
            "settings" | "downloads-open" | "shield-open" | "bookmarks-open" | "command-open"
            | "more" => self.toggle_panel(command)?,
            "sidebar-toggle" => self.toggle_sidebar()?,
            "search-tabs" => self.search_tabs(),
            "focus" => self.focus_address(),
            "tab-menu" => {
                if let Some(id) = tab_id
                    && self.tabs.iter().any(|tab| tab.id == id)
                {
                    self.panel = PanelCommandState::open("context");
                    self.context_tab = Some(id);
                }
            }
            "tab-sleep" => {
                if let Some(id) = tab_id {
                    self.sleep_tab(id, window)?;
                }
            }
            "sleep-others" | "tab-sleep-others" => {
                if command == "tab-sleep-others" {
                    self.close_panel();
                }
                self.sleep_other_tabs()?;
            }
            "tab-group" => {
                if let Some(id) = tab_id {
                    self.set_tab_group(id, &text("name"))?;
                }
            }
            "tab-close-others" => {
                if let Some(id) = tab_id
                    && self.tabs.iter().any(|tab| tab.id == id)
                {
                    self.switch_tab(id)?;
                    self.close_other_tabs()?;
                }
            }
            "new-workspace" => {
                let mut name = text("name");
                if name.trim().is_empty() {
                    name = next_workspace_name(&self.groups.workspaces);
                }
                self.create_workspace(&name, window)?;
            }
            "workspace-switch" => self.switch_workspace(&text("name"), window)?,
            "workspace-sleep" => self.hibernate_workspace(window)?,
            "split-toggle" => self.toggle_split(window)?,
            "split-with" => {
                if let Some(id) = tab_id {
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
            "reader" | "reader-toggle" => {
                if self.active_tab()?.is_new_tab {
                    return Err("Open a web page to use reader mode.".to_string());
                }
                self.toggle_reader()?;
            }
            "reader-exit" => self.exit_reader()?,
            "focus-mode" | "focus-toggle" => self.compact_mode = !self.compact_mode,
            "devtools" => self.toggle_eruda()?,
            "print" => self
                .active_webview()?
                .evaluate_script("window.print();")
                .map_err(display_error)?,
            "find" | "find-open" if message["value"].is_null() => {
                self.close_panel();
                self.find_open = true;
                append_ui_log(&self.ui_log_file, "find:open")?;
                self.pending_scripts
                    .push("if(window.showFindBar)window.showFindBar();".to_string());
            }
            "find" => {
                let query = text("value");
                let backward = message["backward"].as_bool().unwrap_or(false);
                // JSON string literals are valid JavaScript; Rust's Debug
                // escaping is not for every character.
                let script = format!(
                    "window.find({},false,{backward},true,false,true,false);",
                    json!(query)
                );
                self.active_webview()?
                    .evaluate_script(&script)
                    .map_err(display_error)?;
            }
            "find-close" => {
                self.find_open = false;
                self.focus_page = true;
            }
            "zoom-in" => self.zoom_step(0.1)?,
            "zoom-out" => self.zoom_step(-0.1)?,
            "zoom-reset" => self.set_zoom(1.0)?,
            "set-setting" => self.update_setting(&message["key"], &message["value"])?,
            "downloads-clear" => {
                self.downloads.retain(DownloadEntry::is_active);
                self.save_downloads()?;
            }
            "download-remove" => {
                let id = message["id"].as_u64();
                self.downloads
                    .retain(|download| Some(download.id) != id || download.is_active());
                self.save_downloads()?;
            }
            "download-cancel" => {
                if let Some(id) = tab_id {
                    self.transfers.cancel(id)?;
                }
            }
            "prompt-answer" => {
                // The key stops a late click from answering the next question.
                if message["key"].as_u64() == self.prompts.front().map(|prompt| prompt.key) {
                    self.answer_prompt(&text("choice"))?;
                    self.close_panel();
                }
            }
            "set-site-exception" => {
                let enabled = message["enabled"]
                    .as_bool()
                    .ok_or_else(|| "enabled must be a boolean.".to_string())?;
                self.set_site_exception(&text("origin"), enabled)?;
            }
            "remove-site-exception" => self.set_site_exception(&text("origin"), false)?,
            "remove-permission" => {
                let mut permissions = self.permissions.clone();
                permissions.forget("notifications", &text("origin"));
                save_json_file(&self.permissions_file, &permissions.to_value())?;
                self.permissions = permissions;
            }
            "download-open-folder" => {
                let requested = message["path"].as_str().map(PathBuf::from);
                // Only paths that Francium itself recorded may be revealed.
                let known = requested.filter(|path| {
                    self.downloads
                        .iter()
                        .any(|download| download.path.as_ref() == Some(path))
                });
                open_download_folder(known.as_deref())?;
            }
            "bookmark-toggle" => self.toggle_bookmark(Vec::new())?,
            "bookmark-add" => self.add_bookmark(parse_tags(&message["tags"]))?,
            "bookmark-remove" => self.remove_bookmark(&text("url"))?,
            _ => return Err(format!("Unknown toolbar command: {command}")),
        }
        Ok(())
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
        let bounds = ui::bounds(window, self.layout(), self.find_open);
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
            region: None,
            visible: false,
            blocked_http: None,
            last_active: Instant::now(),
            privacy: PrivacyStats::default(),
            webview: None,
            exception_script: ScriptId::default(),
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
        let strict_https = self.strict_https.clone();
        let builder = webview_builder(&mut self.web_context)
            .with_bounds(target_bounds.rect())
            .with_visible(false)
            .with_initialization_script(privacy_initialization_script(
                id,
                &self.settings,
                self.fingerprint_seed,
                &self.exceptions,
            ))
            .with_initialization_script(ui::navigation_script())
            .with_initialization_script(ui::reader_script())
            .with_ipc_handler({
                let proxy = self.proxy.clone();
                move |request| {
                    let _ = proxy.send_event(AppEvent::Page(id, request.body().clone()));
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
        native::attach_downloads(&webview, id, self.proxy.clone(), self.transfers.clone())?;
        native::attach_error_page(&webview, self.proxy.clone())?;
        self.permission_requests
            .attach(&webview, id, self.proxy.clone())?;
        let tab = self
            .tabs
            .iter_mut()
            .find(|tab| tab.id == id)
            .ok_or_else(|| "Cannot store the recreated tab.".to_string())?;
        tab.webview = Some(webview);
        tab.exception_script = ScriptId::default();
        tab.applied_bounds = Some(target_bounds);
        tab.region = None;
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
        self.release_webview(id)?;
        self.tabs.retain(|tab| tab.id != id);
        self.save_groups()
    }

    fn undo_close(&mut self, window: &Window) -> Result<(), String> {
        let Some(closed) = self.closed_tabs.pop() else {
            return Ok(());
        };
        let url = (!closed.url.is_empty()).then_some(closed.url);
        let id = self.create_tab(window, url)?;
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
            return append_ui_log(&self.ui_log_file, "eruda:off");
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
        append_ui_log(&self.ui_log_file, "eruda:on")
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
        if previous_id != self.active_id {
            for tab in &mut self.tabs {
                if tab.id == self.active_id || tab.id == previous_id {
                    tab.last_active = Instant::now();
                }
            }
        }
        self.apply_layout(window)?;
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
        let state = self.ui_state()?;
        let panel = self.panel.name();
        let layout = self.layout();
        let mut script = format!("window.updateState({state});");
        match panel {
            "settings" => script.push_str(&format!(
                "window.showFranciumSettings({},{},{});",
                state["settings"], state["exceptions"], state["permissions"]
            )),
            "downloads" => script.push_str(&format!(
                "window.showFranciumDownloads({});",
                state["downloads"]
            )),
            _ => {}
        }
        if panel == "sidebar" || layout == LayoutMode::Sidebar {
            script.push_str(&format!("window.showFranciumSidebar({state});"));
        }
        if panel.is_empty() {
            script.push_str("window.closeFranciumOverlay();");
        }
        self.shell.evaluate_script(&script).map_err(display_error)?;

        let active = self.active_tab()?;
        if let Some(webview) = &active.webview
            && active.is_new_tab
        {
            let mut stats = self.session_privacy.value();
            stats["shield_active"] = json!(self.settings.block_ads_trackers);
            stats["glass_ui"] = json!(self.settings.glass_ui);
            webview
                .evaluate_script(&format!(
                    "if(window.updateSessionStats)window.updateSessionStats({stats});"
                ))
                .map_err(display_error)?;
        }
        Ok(())
    }

    fn ui_state(&self) -> Result<Value, String> {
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
        let library_open = self.panel.name() == "bookmarks";
        let bookmarks = if library_open {
            self.bookmarks
                .iter()
                .rev()
                .take(500)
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
        let history = if library_open {
            self.history
                .iter()
                .rev()
                .take(500)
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
        Ok(json!({
            "active": self.active_id,
            "url": active.url,
            "is_new_tab": active.is_new_tab,
            "layout": self.layout().as_str(),
            "panel": self.panel.name(),
            "context_tab": self.context_tab,
            "glass_ui": self.settings.glass_ui,
            "settings": settings_ui_value(&self.settings),
            "privacy": self.session_privacy.value(),
            "shield_active": self.settings.block_ads_trackers,
            "site_origin": web_origin(&active.url),
            "site_paused": web_origin(&active.url)
                .is_some_and(|origin| self.exceptions.contains(&origin)),
            "exceptions": self.exceptions.origins(),
            "permissions": self
                .permissions
                .saved("notifications")
                .into_iter()
                .map(|(origin, allow)| json!({"origin": origin, "allow": allow}))
                .collect::<Vec<_>>(),
            "prompt": self.prompt_value(),
            "compact_mode": self.compact_mode,
            "find_open": self.find_open,
            "active_workspace": self.groups.active_workspace,
            "workspaces": self.groups.workspaces,
            "bookmark_active": self.bookmarks.iter().any(|bookmark| bookmark.url == active.url),
            "reader_mode": active.reader_mode,
            "split": self.split_view.is_some(),
            "can_back": can_back,
            "can_forward": can_forward,
            "can_reopen": !self.closed_tabs.is_empty(),
            "bookmarks": bookmarks,
            "history": history,
            "downloads": self.downloads.iter().rev().map(DownloadEntry::to_value)
                .collect::<Vec<_>>(),
            "tabs": self.tabs.iter().map(|tab| json!({
                "id": tab.id,
                "title": tab.title,
                "url": tab.url,
                "favicon": tab.favicon,
                "is_new_tab": tab.is_new_tab,
                "hibernated": tab.webview.is_none(),
                "workspace": tab.workspace,
                "group": tab.group,
                "dimmed": tab.id != self.active_id
                    && now.saturating_duration_since(tab.last_active) >= Duration::from_secs(300),
            })).collect::<Vec<_>>(),
        }))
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
        self.save_groups()
    }

    fn sleep_tab(&mut self, id: u64, window: &Window) -> Result<(), String> {
        let Some(index) = self.tabs.iter().position(|tab| tab.id == id) else {
            return Ok(());
        };
        if self.tabs[index].is_new_tab || self.transfers.is_busy(id) {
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
            if tab.id != self.active_id && !tab.is_new_tab && !self.transfers.is_busy(tab.id) {
                tab.webview = None;
                tab.visible = false;
            }
        }
        self.save_groups()
    }

    fn close_other_tabs(&mut self) -> Result<(), String> {
        let others: Vec<u64> = self
            .tabs
            .iter()
            .filter(|tab| tab.id != self.active_id)
            .map(|tab| tab.id)
            .collect();
        for id in others {
            self.release_webview(id)?;
        }
        self.tabs.retain(|tab| tab.id == self.active_id);
        self.split_view = None;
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
        self.save_groups()
    }

    fn toggle_split(&mut self, window: &Window) -> Result<(), String> {
        if self.split_view.is_some() {
            return self.close_split();
        }
        let other = self
            .tabs
            .iter()
            .find(|tab| tab.id != self.active_id && tab.workspace == self.groups.active_workspace)
            .map(|tab| tab.id);
        // With a single tab, split beside a fresh one instead of failing.
        let other = match other {
            Some(id) => id,
            None => self.create_tab(window, None)?,
        };
        self.split_with(other)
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

fn open_download_folder(path: Option<&Path>) -> Result<(), String> {
    let mut explorer = std::process::Command::new("explorer.exe");
    match path {
        // explorer.exe needs the quotes around the path only, which the
        // standard argument quoting cannot express.
        Some(path) if path.exists() => {
            explorer.raw_arg(format!("/select,\"{}\"", path.display()));
        }
        _ => {
            let downloads = std::env::var_os("USERPROFILE")
                .map(PathBuf::from)
                .ok_or_else(|| "The Downloads folder is unavailable.".to_string())?
                .join("Downloads");
            explorer.arg(downloads);
        }
    }
    explorer
        .spawn()
        .map_err(|error| format!("Cannot open download folder: {error}"))?;
    Ok(())
}

fn next_workspace_name(existing: &[String]) -> String {
    let mut index = existing.len() + 1;
    loop {
        let name = format!("Workspace {index}");
        if !existing.contains(&name) {
            return name;
        }
        index += 1;
    }
}

/// Shortcuts that `ui/navigation.js` may forward from a web page.
fn is_page_shortcut(command: &str) -> bool {
    matches!(
        command,
        "new"
            | "close-active"
            | "focus"
            | "search-tabs"
            | "next"
            | "reload"
            | "undo-close"
            | "reader-toggle"
            | "zoom-in"
            | "zoom-out"
            | "zoom-reset"
            | "print"
            | "find"
            | "focus-mode"
            | "devtools"
            | "back"
            | "forward"
    )
}

/// One bounded line per entry, so the log cannot be forged or flooded.
fn sanitize_log_entry(entry: &str) -> String {
    entry
        .chars()
        .filter(|character| !character.is_control())
        .take(300)
        .collect()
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
        "layout_mode": settings.layout_mode.as_str(),
        "glass_ui": settings.glass_ui,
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
            if settings.vertical_tabs {
                settings.layout_mode = LayoutMode::Sidebar;
            } else if settings.layout_mode == LayoutMode::Sidebar {
                settings.layout_mode = LayoutMode::Topbar;
            }
        }
        "layout_mode" => {
            settings.layout_mode = value
                .as_str()
                .and_then(LayoutMode::parse)
                .ok_or_else(|| "layout_mode must be topbar, sidebar, or rail.".to_string())?;
            settings.vertical_tabs = settings.layout_mode == LayoutMode::Sidebar;
        }
        "glass_ui" => {
            settings.glass_ui = value
                .as_bool()
                .ok_or_else(|| "glass_ui must be a boolean.".to_string())?;
        }
        _ => return Err(format!("Unknown setting: {key}")),
    }
    Ok(settings)
}

fn privacy_initialization_script(
    id: u64,
    settings: &Settings,
    fingerprint_seed: u32,
    exceptions: &ShieldExceptions,
) -> String {
    let ad_hosts = json!(AD_HOSTS).to_string();
    let tracker_hosts = json!(TRACKER_HOSTS).to_string();
    let config = privacy_settings_value(settings).to_string();
    PRIVACY_SCRIPT
        .replace("__TAB_ID__", &id.to_string())
        .replace("__AD_HOSTS__", &ad_hosts)
        .replace("__TRACKER_HOSTS__", &tracker_hosts)
        .replace("__SETTINGS__", &config)
        .replace("__EXCEPTIONS__", &json!(exceptions.origins()).to_string())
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
        layout_mode: match value.get("layout_mode") {
            None => LayoutMode::Topbar,
            Some(value) => value
                .as_str()
                .and_then(LayoutMode::parse)
                .ok_or_else(|| format!("Invalid layout_mode in {}.", path.display()))?,
        },
        glass_ui: setting_bool(&value, "glass_ui", false)?,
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

/// `null` when the file is absent or unreadable.
fn load_optional_json(path: &Path) -> Value {
    fs::read_to_string(path)
        .ok()
        .and_then(|content| serde_json::from_str(&content).ok())
        .unwrap_or_default()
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
        "layout_mode": settings.layout_mode.as_str(),
        "glass_ui": settings.glass_ui,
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

#[derive(Clone, Copy, Debug, PartialEq)]
struct WindowRegion {
    hwnd: isize,
    width: i32,
    height: i32,
    diameter: i32,
}

/// Rounds a child window, or restores its full rectangle when `region` is `None`.
fn set_window_region(hwnd: isize, region: Option<WindowRegion>) -> Result<(), String> {
    let handle = match region {
        // The right and bottom edges of a GDI region are exclusive.
        Some(region) => unsafe {
            CreateRoundRectRgn(
                0,
                0,
                region.width + 1,
                region.height + 1,
                region.diameter,
                region.diameter,
            )
        },
        None => 0,
    };
    if region.is_some() && handle == 0 {
        return Err("Cannot create the page frame region.".to_string());
    }
    // On success the window owns the region; otherwise it is still ours to free.
    if unsafe { SetWindowRgn(hwnd, handle, 1) } == 0 {
        if handle != 0 {
            unsafe { DeleteObject(handle) };
        }
        return Err("Cannot shape the page WebView.".to_string());
    }
    Ok(())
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
        let script = privacy_initialization_script(
            17,
            &Settings::default(),
            123456,
            &ShieldExceptions::default(),
        );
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
    fn layout_and_glass_settings_default_serialize_and_validate() {
        let defaults = Settings::default();
        assert_eq!(settings_ui_value(&defaults)["layout_mode"], "topbar");
        assert_eq!(settings_ui_value(&defaults)["glass_ui"], false);

        let path =
            std::env::temp_dir().join(format!("francium-layout-{}.json", std::process::id()));
        save_settings(&path, &defaults).unwrap();
        let saved: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(saved["layout_mode"], "topbar");
        assert_eq!(saved["glass_ui"], false);

        let rail = updated_settings(&defaults, "layout_mode", &json!("rail")).unwrap();
        let rail = updated_settings(&rail, "glass_ui", &json!(true)).unwrap();
        save_settings(&path, &rail).unwrap();
        let loaded = load_settings(&path).unwrap();
        assert_eq!(loaded.layout_mode, LayoutMode::Rail);
        assert!(loaded.glass_ui);

        // Files written by earlier releases have neither key.
        fs::write(&path, r#"{"vertical_tabs":true}"#).unwrap();
        let legacy = load_settings(&path).unwrap();
        assert_eq!(legacy.effective_layout(), LayoutMode::Sidebar);
        assert!(!legacy.glass_ui);
        fs::write(&path, r#"{"layout_mode":"floating"}"#).unwrap();
        assert!(load_settings(&path).is_err());
        fs::remove_file(path).unwrap();

        assert!(updated_settings(&defaults, "layout_mode", &json!("floating")).is_err());
        assert!(updated_settings(&defaults, "glass_ui", &json!("yes")).is_err());
    }

    #[test]
    fn layout_mode_and_vertical_tabs_stay_consistent() {
        let defaults = Settings::default();
        let sidebar = updated_settings(&defaults, "vertical_tabs", &json!(true)).unwrap();
        assert_eq!(sidebar.layout_mode, LayoutMode::Sidebar);
        let topbar = updated_settings(&sidebar, "layout_mode", &json!("topbar")).unwrap();
        assert!(!topbar.vertical_tabs);
        assert_eq!(topbar.effective_layout(), LayoutMode::Topbar);
    }

    #[test]
    fn panel_commands_toggle_and_switch_without_getting_stuck() {
        let closed = PanelCommandState::default();
        let step = |command: &str, state: &PanelCommandState| {
            panel_command_state(command, state.clone()).unwrap()
        };
        let more = step("more", &closed);
        assert!(more.is_overlay());
        assert_eq!(more.name(), "more");
        // Choosing the sidebar from the More menu must open it, not close it.
        let sidebar = step("sidebar-toggle", &more);
        assert_eq!(sidebar.name(), "sidebar");
        let settings = step("settings", &sidebar);
        assert_eq!(settings.name(), "settings");
        assert_eq!(step("settings", &settings), closed);
        assert_eq!(step("more", &more), closed);
        assert_eq!(step("overlay-close", &settings), closed);
        assert!(panel_command_state("navigate", closed).is_none());
    }

    #[test]
    fn web_pages_can_only_forward_navigation_shortcuts() {
        assert!(is_page_shortcut("new"));
        assert!(is_page_shortcut("search-tabs"));
        for command in [
            "set-setting",
            "downloads-clear",
            "download-open-folder",
            "bookmark-remove",
            "settings",
        ] {
            assert!(!is_page_shortcut(command), "{command}");
        }
        assert_eq!(sanitize_log_entry("click:more\nforged"), "click:moreforged");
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
