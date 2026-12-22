//! The download list and its `downloads.json` form.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

pub const LIMIT: usize = 50;

pub const DOWNLOADING: &str = "downloading";
pub const DONE: &str = "done";
pub const CANCELLED: &str = "cancelled";
pub const FAILED: &str = "failed";
/// Waiting for Keep or Discard.
pub const PENDING: &str = "pending";
pub const DISCARDED: &str = "discarded";
pub const INTERRUPTED: &str = "interrupted";

#[derive(Clone, Debug, PartialEq)]
pub struct DownloadEntry {
    pub id: u64,
    pub url: String,
    pub filename: String,
    pub path: Option<PathBuf>,
    pub status: String,
    pub received: u64,
    /// Zero when the server does not say.
    pub total: u64,
}

impl DownloadEntry {
    pub fn is_active(&self) -> bool {
        self.status == DOWNLOADING || self.status == PENDING
    }

    pub fn to_value(&self) -> Value {
        json!({
            "id": self.id,
            "url": self.url,
            "filename": self.filename,
            "path": self.path.as_ref().map(|path| path.to_string_lossy()),
            "status": self.status,
            "received": self.received,
            "total": self.total,
        })
    }
}

/// Programs and scripts that can run code when opened.
pub fn is_dangerous(filename: &str) -> bool {
    // Windows ignores trailing dots and spaces, so `setup.exe.` still runs.
    let extension = Path::new(filename.trim_end_matches(['.', ' ']))
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    matches!(
        extension.as_str(),
        "exe" | "msi" | "bat" | "cmd" | "com" | "scr" | "ps1" | "vbs" | "js" | "jar" | "reg"
    )
}

/// `name.ext`, then `name (1).ext`, `name (2).ext`, until `taken` says no.
pub fn unique_path(directory: &Path, filename: &str, taken: impl Fn(&Path) -> bool) -> PathBuf {
    let name = Path::new(filename);
    let stem = name
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("download");
    let extension = name
        .extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| format!(".{extension}"))
        .unwrap_or_default();
    let mut target = directory.join(filename);
    let mut counter = 1;
    while taken(&target) {
        target = directory.join(format!("{stem} ({counter}){extension}"));
        counter += 1;
    }
    target
}

/// Drops the oldest finished entries beyond the limit.
pub fn trim(downloads: &mut Vec<DownloadEntry>) {
    let mut index = 0;
    while downloads.len() > LIMIT && index < downloads.len() {
        if downloads[index].is_active() {
            index += 1;
        } else {
            downloads.remove(index);
        }
    }
}

/// Oldest first. A transfer that was running when Francium closed cannot be
/// resumed, so it is reported as interrupted.
pub fn load(path: &Path) -> Result<Vec<DownloadEntry>, String> {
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
    let mut downloads: Vec<DownloadEntry> = entries
        .iter()
        .filter_map(|entry| {
            let status = entry["status"].as_str().unwrap_or(CANCELLED);
            Some(DownloadEntry {
                id: 0,
                url: entry["url"].as_str()?.to_string(),
                filename: entry["filename"].as_str()?.to_string(),
                path: entry["path"].as_str().map(PathBuf::from),
                status: if status == DOWNLOADING || status == PENDING {
                    INTERRUPTED.to_string()
                } else {
                    status.to_string()
                },
                received: entry["received"].as_u64().unwrap_or(0),
                total: entry["total"].as_u64().unwrap_or(0),
            })
        })
        .collect();
    trim(&mut downloads);
    for (id, entry) in (1..).zip(&mut downloads) {
        entry.id = id;
    }
    Ok(downloads)
}

pub fn save(path: &Path, downloads: &[DownloadEntry]) -> Result<(), String> {
    let entries: Vec<Value> = downloads.iter().map(DownloadEntry::to_value).collect();
    let content = serde_json::to_string_pretty(&json!({ "downloads": entries }))
        .map_err(|error| format!("Cannot serialize downloads: {error}"))?;
    fs::write(path, content).map_err(|error| format!("Cannot save {}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: u64, status: &str) -> DownloadEntry {
        DownloadEntry {
            id,
            url: format!("https://example.com/{id}.zip"),
            filename: format!("{id}.zip"),
            path: Some(PathBuf::from(format!("{id}.zip"))),
            status: status.to_string(),
            received: 5,
            total: 10,
        }
    }

    #[test]
    fn dangerous_extensions_ignore_case_and_trailing_dots() {
        for name in [
            "a.exe", "a.MSI", "a.bat", "a.cmd", "a.com", "a.scr", "a.ps1", "a.vbs", "a.js",
            "a.jar", "a.reg", "a.exe.", "a.exe ",
        ] {
            assert!(is_dangerous(name), "{name}");
        }
        assert!(!is_dangerous("document.pdf"));
        assert!(!is_dangerous("archive.exe.zip"));
        assert!(!is_dangerous("exe"));
    }

    #[test]
    fn conflicting_names_are_numbered() {
        let directory = Path::new("d");
        let existing = [directory.join("a.zip"), directory.join("a (1).zip")];
        let taken = |path: &Path| existing.iter().any(|other| other == path);
        assert_eq!(
            unique_path(directory, "a.zip", taken),
            directory.join("a (2).zip")
        );
        assert_eq!(unique_path(directory, "b", taken), directory.join("b"));
    }

    #[test]
    fn list_is_capped_and_running_entries_reload_as_interrupted() {
        let mut downloads: Vec<_> = (1..=60).map(|id| entry(id, DONE)).collect();
        downloads[0].status = DOWNLOADING.to_string();
        trim(&mut downloads);
        assert_eq!(downloads.len(), LIMIT);
        assert_eq!(downloads[0].id, 1);
        assert_eq!(downloads[1].id, 12);

        let path =
            std::env::temp_dir().join(format!("francium-downloads-{}.json", std::process::id()));
        save(&path, &downloads).unwrap();
        let loaded = load(&path).unwrap();
        fs::remove_file(&path).unwrap();
        assert_eq!(loaded.len(), LIMIT);
        assert_eq!(loaded[0].status, INTERRUPTED);
        assert_eq!(loaded[0].url, "https://example.com/1.zip");
        assert_eq!(loaded[49].status, DONE);
        assert_eq!(loaded[49].total, 10);
    }
}
