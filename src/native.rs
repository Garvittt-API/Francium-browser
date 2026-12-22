//! The few WebView2 features wry does not expose, reached through the
//! `ICoreWebView2` handle that wry hands out.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use serde_json::json;
use tao::event_loop::EventLoopProxy;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::{
    AddScriptToExecuteOnDocumentCreatedCompletedHandler, BytesReceivedChangedEventHandler,
    DownloadStartingEventHandler, ExecuteScriptCompletedHandler, HistoryChangedEventHandler,
    NavigationCompletedEventHandler, PermissionRequestedEventHandler, StateChangedEventHandler,
    take_pwstr,
};
use windows_core::{BOOL, HSTRING, Interface, PWSTR};
use wry::{WebView, WebViewExtWindows};

use crate::browser::AppEvent;
use crate::downloads::{self, DownloadEntry};

const ERROR_PAGE_HTML: &str = include_str!("../ui/error-page.html");

fn read_string(
    get: impl FnOnce(*mut PWSTR) -> windows_core::Result<()>,
) -> windows_core::Result<String> {
    let mut value = PWSTR::null();
    get(&mut value)?;
    Ok(take_pwstr(value))
}

/// `None` while the operation is still running.
fn finished(
    operation: &ICoreWebView2DownloadOperation,
) -> windows_core::Result<Option<(&'static str, u64)>> {
    let mut state = COREWEBVIEW2_DOWNLOAD_STATE::default();
    let mut reason = COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON::default();
    let mut received = 0_i64;
    unsafe {
        operation.State(&mut state)?;
        operation.InterruptReason(&mut reason)?;
        operation.BytesReceived(&mut received)?;
    }
    let status = if state == COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED {
        downloads::DONE
    } else if state != COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED {
        return Ok(None);
    } else if reason == COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_CANCELED {
        downloads::CANCELLED
    } else {
        downloads::FAILED
    };
    Ok(Some((status, received.max(0) as u64)))
}

struct Transfer {
    tab: u64,
    path: PathBuf,
    operation: ICoreWebView2DownloadOperation,
    /// Present while the Keep or Discard question is open.
    question: Option<(
        ICoreWebView2DownloadStartingEventArgs,
        ICoreWebView2Deferral,
    )>,
}

/// Live WebView2 download operations. COM objects stay on the UI thread; only
/// plain data travels through the event loop.
#[derive(Clone, Default)]
pub struct Transfers {
    active: Rc<RefCell<HashMap<u64, Transfer>>>,
    last_id: Rc<Cell<u64>>,
}

impl Transfers {
    /// Continue numbering after the entries restored from disk.
    pub fn starting_after(last_id: u64) -> Self {
        let transfers = Self::default();
        transfers.last_id.set(last_id);
        transfers
    }

    pub fn is_busy(&self, tab: u64) -> bool {
        self.active
            .borrow()
            .values()
            .any(|transfer| transfer.tab == tab)
    }

    pub fn finish(&self, id: u64) {
        self.active.borrow_mut().remove(&id);
    }

    pub fn cancel(&self, id: u64) -> Result<(), String> {
        let operation = self
            .active
            .borrow()
            .get(&id)
            .map(|transfer| transfer.operation.clone());
        if let Some(operation) = operation {
            unsafe { operation.Cancel() }
                .map_err(|error| format!("Cannot cancel the download: {error}"))?;
        }
        Ok(())
    }

    /// The final state of a download, if it is over. WebView2 does not raise
    /// `StateChanged` for completion after a deferred Keep, so that path asks.
    pub fn outcome(&self, id: u64) -> Option<(&'static str, u64)> {
        let active = self.active.borrow();
        let transfer = active.get(&id)?;
        if transfer.question.is_some() {
            return None;
        }
        let operation = &transfer.operation;
        if let Some(outcome) = finished(operation).ok()? {
            return Some(outcome);
        }
        let (mut received, mut total) = (0_i64, 0_i64);
        unsafe {
            operation.BytesReceived(&mut received).ok()?;
            operation.TotalBytesToReceive(&mut total).ok()?;
        }
        let on_disk = fs::metadata(&transfer.path).ok()?.len();
        (total > 0 && received >= total && on_disk == total as u64)
            .then_some((downloads::DONE, total as u64))
    }

    /// Answers the Keep or Discard question.
    pub fn answer(&self, id: u64, keep: bool) -> Result<(), String> {
        let question = self
            .active
            .borrow_mut()
            .get_mut(&id)
            .and_then(|transfer| transfer.question.take());
        if !keep {
            self.finish(id);
        }
        if let Some((args, deferral)) = question {
            unsafe { args.SetCancel(!keep).and_then(|()| deferral.Complete()) }
                .map_err(|error| format!("Cannot resolve the download: {error}"))?;
        }
        Ok(())
    }

    fn start(
        &self,
        tab: u64,
        proxy: &EventLoopProxy<AppEvent>,
        args: ICoreWebView2DownloadStartingEventArgs,
    ) -> windows_core::Result<()> {
        let operation = unsafe { args.DownloadOperation()? };
        let url = read_string(|value| unsafe { operation.Uri(value) })?;
        // WebView2's suggestion already honours Content-Disposition.
        let suggested = PathBuf::from(read_string(|value| unsafe { args.ResultFilePath(value) })?);
        let suggested_name = suggested
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("download");
        let directory = std::env::var_os("USERPROFILE")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join("Downloads");
        let _ = fs::create_dir_all(&directory);
        let path = downloads::unique_path(&directory, suggested_name, |path| {
            path.exists()
                || self
                    .active
                    .borrow()
                    .values()
                    .any(|transfer| transfer.path == path)
        });
        let filename = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("download")
            .to_string();
        let dangerous = downloads::is_dangerous(&filename);

        let id = self.last_id.get() + 1;
        self.last_id.set(id);
        let mut total = 0_i64;
        unsafe {
            args.SetResultFilePath(&HSTRING::from(path.as_path()))?;
            // Francium shows its own download list instead of the Edge flyout.
            args.SetHandled(true)?;
            operation.TotalBytesToReceive(&mut total)?;
        }
        let question = if dangerous {
            Some((args.clone(), unsafe { args.GetDeferral()? }))
        } else {
            None
        };

        let mut token = 0_i64;
        let progress = proxy.clone();
        let mut last_report: Option<Instant> = None;
        unsafe {
            operation.add_BytesReceivedChanged(
                &BytesReceivedChangedEventHandler::create(Box::new(move |operation, _| {
                    let Some(operation) = operation else {
                        return Ok(());
                    };
                    if last_report.is_some_and(|last| last.elapsed() < Duration::from_millis(400)) {
                        return Ok(());
                    }
                    last_report = Some(Instant::now());
                    let (mut received, mut total) = (0_i64, 0_i64);
                    operation.BytesReceived(&mut received)?;
                    operation.TotalBytesToReceive(&mut total)?;
                    let _ = progress.send_event(AppEvent::DownloadProgress(
                        id,
                        received.max(0) as u64,
                        total.max(0) as u64,
                    ));
                    Ok(())
                })),
                &mut token,
            )?;
        }
        let state_proxy = proxy.clone();
        unsafe {
            operation.add_StateChanged(
                &StateChangedEventHandler::create(Box::new(move |operation, _| {
                    let Some(operation) = operation else {
                        return Ok(());
                    };
                    let Some((status, received)) = finished(&operation)? else {
                        return Ok(());
                    };
                    let _ = state_proxy.send_event(AppEvent::DownloadEnded(id, status, received));
                    Ok(())
                })),
                &mut token,
            )?;
        }

        self.active.borrow_mut().insert(
            id,
            Transfer {
                tab,
                path: path.clone(),
                operation,
                question,
            },
        );
        let _ = proxy.send_event(AppEvent::DownloadStarted(
            tab,
            DownloadEntry {
                id,
                url,
                filename,
                path: Some(path),
                status: if dangerous {
                    downloads::PENDING
                } else {
                    downloads::DOWNLOADING
                }
                .to_string(),
                received: 0,
                total: total.max(0) as u64,
            },
        ));
        Ok(())
    }
}

/// wry registers its own handler first, which accepts every download; this one
/// runs after it and has the last word on the target path.
pub fn attach_downloads(
    webview: &WebView,
    tab: u64,
    proxy: EventLoopProxy<AppEvent>,
    transfers: Transfers,
) -> Result<(), String> {
    let attach = || -> windows_core::Result<()> {
        let webview: ICoreWebView2_4 = webview.webview().cast()?;
        let mut token = 0_i64;
        unsafe {
            webview.add_DownloadStarting(
                &DownloadStartingEventHandler::create(Box::new(move |_, args| match args {
                    Some(args) => transfers.start(tab, &proxy, args),
                    None => Ok(()),
                })),
                &mut token,
            )
        }
    };
    attach().map_err(|error| format!("Cannot watch downloads: {error}"))
}

fn network_error(status: COREWEBVIEW2_WEB_ERROR_STATUS) -> Option<&'static str> {
    match status {
        COREWEBVIEW2_WEB_ERROR_STATUS_HOST_NAME_NOT_RESOLVED => {
            Some("The server name could not be found.")
        }
        COREWEBVIEW2_WEB_ERROR_STATUS_CANNOT_CONNECT => Some("The connection could not be made."),
        COREWEBVIEW2_WEB_ERROR_STATUS_SERVER_UNREACHABLE => Some("The server is unreachable."),
        COREWEBVIEW2_WEB_ERROR_STATUS_TIMEOUT => Some("The server took too long to respond."),
        COREWEBVIEW2_WEB_ERROR_STATUS_DISCONNECTED => Some("You appear to be offline."),
        _ => None,
    }
}

/// Rewrites the engine's error document in place, so the address, Back and
/// Reload keep working. Certificate warnings are left to the engine.
fn error_page_script(url: &str, reason: &str) -> String {
    let page = json!(ERROR_PAGE_HTML);
    let url = json!(url);
    let reason = json!(reason);
    format!(
        "(()=>{{const page=new DOMParser().parseFromString({page},'text/html');\
         document.replaceChild(document.adoptNode(page.documentElement),document.documentElement);\
         document.title='Cannot load page';\
         document.getElementById('error-url').textContent={url};\
         document.getElementById('error-reason').textContent={reason};\
         document.getElementById('retry-btn').addEventListener('click',()=>location.reload());}})()"
    )
}

pub fn attach_error_page(webview: &WebView, proxy: EventLoopProxy<AppEvent>) -> Result<(), String> {
    let mut token = 0_i64;
    let handler = NavigationCompletedEventHandler::create(Box::new(move |webview, args| {
        let (Some(webview), Some(args)) = (webview, args) else {
            return Ok(());
        };
        let mut success = BOOL::default();
        let mut status = COREWEBVIEW2_WEB_ERROR_STATUS::default();
        unsafe {
            args.IsSuccess(&mut success)?;
            args.WebErrorStatus(&mut status)?;
        }
        if success.as_bool() {
            return Ok(());
        }
        let Some(reason) = network_error(status) else {
            return Ok(());
        };
        let url = read_string(|value| unsafe { webview.Source(value) })?;
        let _ = proxy.send_event(AppEvent::LoadFailed(status.0));
        let script = HSTRING::from(error_page_script(&url, reason));
        let done = ExecuteScriptCompletedHandler::create(Box::new(|_, _| Ok(())));
        unsafe { webview.ExecuteScript(&script, &done) }
    }));
    unsafe {
        webview
            .webview()
            .add_NavigationCompleted(&handler, &mut token)
    }
    .map_err(|error| format!("Cannot watch page loads: {error}"))
}

/// Reports changes to the back and forward list, including `history.pushState`.
pub fn attach_history(webview: &WebView, proxy: EventLoopProxy<AppEvent>) -> Result<(), String> {
    let mut token = 0_i64;
    let handler = HistoryChangedEventHandler::create(Box::new(move |_, _| {
        let _ = proxy.send_event(AppEvent::HistoryChanged);
        Ok(())
    }));
    unsafe { webview.webview().add_HistoryChanged(&handler, &mut token) }
        .map_err(|error| format!("Cannot watch page history: {error}"))
}

/// The page's document title, as the engine reports it.
pub fn document_title(webview: &WebView) -> String {
    let webview = webview.webview();
    read_string(|value| unsafe { webview.DocumentTitle(value) }).unwrap_or_default()
}

/// Permission prompts that wry and WebView2 leave unanswered.
#[derive(Clone, Default)]
pub struct PermissionRequests {
    pending: Rc<
        RefCell<
            HashMap<
                u64,
                (
                    ICoreWebView2PermissionRequestedEventArgs,
                    ICoreWebView2Deferral,
                ),
            >,
        >,
    >,
    last_id: Rc<Cell<u64>>,
}

impl PermissionRequests {
    pub fn answer(&self, id: u64, allow: bool) -> Result<(), String> {
        let request = self.pending.borrow_mut().remove(&id);
        if let Some((args, deferral)) = request {
            let state = if allow {
                COREWEBVIEW2_PERMISSION_STATE_ALLOW
            } else {
                COREWEBVIEW2_PERMISSION_STATE_DENY
            };
            unsafe { args.SetState(state).and_then(|()| deferral.Complete()) }
                .map_err(|error| format!("Cannot answer the permission request: {error}"))?;
        }
        Ok(())
    }

    /// Only notifications are handled here. WebView2 already shows its own
    /// prompt for camera, microphone and location, but denies notifications
    /// without asking.
    pub fn attach(
        &self,
        webview: &WebView,
        tab: u64,
        proxy: EventLoopProxy<AppEvent>,
    ) -> Result<(), String> {
        let requests = self.clone();
        let handler = PermissionRequestedEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else { return Ok(()) };
            let mut kind = COREWEBVIEW2_PERMISSION_KIND::default();
            unsafe { args.PermissionKind(&mut kind)? };
            if kind != COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS {
                return Ok(());
            }
            let uri = read_string(|value| unsafe { args.Uri(value) })?;
            // permissions.json is the only memory of the answer.
            if let Ok(args) = args.cast::<ICoreWebView2PermissionRequestedEventArgs3>() {
                unsafe { args.SetSavesInProfile(false)? };
            }
            let deferral = unsafe { args.GetDeferral()? };
            let id = requests.last_id.get() + 1;
            requests.last_id.set(id);
            requests.pending.borrow_mut().insert(id, (args, deferral));
            let _ = proxy.send_event(AppEvent::PermissionAsked {
                request: id,
                tab,
                url: uri,
                name: "notifications",
            });
            Ok(())
        }));
        let mut token = 0_i64;
        unsafe {
            webview
                .webview()
                .add_PermissionRequested(&handler, &mut token)
        }
        .map_err(|error| format!("Cannot watch permission requests: {error}"))
    }
}

/// The id of a document-created script, known once WebView2 has stored it.
pub type ScriptId = Rc<RefCell<Option<String>>>;

/// Replaces a script that runs on every new document of this WebView.
pub fn replace_document_script(
    webview: &WebView,
    script: &str,
    slot: &ScriptId,
) -> Result<(), String> {
    let webview = webview.webview();
    let replace = || -> windows_core::Result<()> {
        if let Some(previous) = slot.borrow_mut().take() {
            unsafe { webview.RemoveScriptToExecuteOnDocumentCreated(&HSTRING::from(previous))? };
        }
        let slot = slot.clone();
        let done = AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(
            move |result, id| {
                if result.is_ok() {
                    *slot.borrow_mut() = Some(id);
                }
                Ok(())
            },
        ));
        unsafe { webview.AddScriptToExecuteOnDocumentCreated(&HSTRING::from(script), &done) }
    };
    replace().map_err(|error| format!("Cannot update the page script: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_page_script_quotes_the_address() {
        let script = error_page_script("https://x.invalid/\"</script>", "Gone.");
        assert!(script.contains(r#"textContent="https://x.invalid/\"</script>""#));
        assert!(ERROR_PAGE_HTML.contains("id=\"error-url\""));
        assert!(ERROR_PAGE_HTML.contains("id=\"error-reason\""));
        assert!(ERROR_PAGE_HTML.contains("id=\"retry-btn\""));
    }
}
