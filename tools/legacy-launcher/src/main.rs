#![windows_subsystem = "windows"]

use std::env;
use std::ffi::{OsStr, OsString};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{self, Child, Command};
use std::thread;
use std::time::{Duration, SystemTime};

const DEFAULT_SETTINGS: &str = "[helium]\npath = \"\"\n\n[launcher]\naggressive = false\n\n[aggressive_flags]\nflags = [\n  \"--renderer-process-limit=3\",\n  \"--in-process-gpu\",\n]\n";
const BENCH_PROFILE_PREFIX: &str = "bench-profile-";
const MB_OK: u32 = 0x0000;
const MB_ICONINFORMATION: u32 = 0x0040;
const MB_ICONERROR: u32 = 0x0010;

#[link(name = "user32")]
extern "system" {
    fn EnumWindows(callback: extern "system" fn(isize, isize) -> i32, parameter: isize) -> i32;
    fn GetWindowThreadProcessId(window: isize, process_id: *mut u32) -> u32;
    fn IsWindowVisible(window: isize) -> i32;
    fn MessageBoxW(window: isize, text: *const u16, title: *const u16, kind: u32) -> i32;
}

#[link(name = "kernel32")]
extern "system" {
    fn GetLocalTime(time: *mut WinSystemTime);
}

#[repr(C)]
struct WinSystemTime {
    year: u16,
    month: u16,
    day_of_week: u16,
    day: u16,
    hour: u16,
    minute: u16,
    second: u16,
    milliseconds: u16,
}

#[derive(Default)]
struct Settings {
    helium_path: Option<String>,
    aggressive: bool,
    aggressive_flags: Vec<String>,
}

struct Arguments {
    flags: Vec<String>,
    urls: Vec<OsString>,
    profile_override: Option<PathBuf>,
    benchmark_mode: bool,
}

struct WindowSearch {
    target_pid: u32,
    found: bool,
}

fn main() {
    if let Err(error) = run() {
        show_message("Francium", &error, MB_ICONERROR);
        process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let executable =
        env::current_exe().map_err(|error| format!("Cannot locate Francium.exe: {error}"))?;
    let app_dir = executable
        .parent()
        .ok_or_else(|| "Cannot determine the Francium folder.".to_string())?;
    let settings_path = app_dir.join("settings.toml");

    if !settings_path.exists() {
        fs::write(&settings_path, DEFAULT_SETTINGS)
            .map_err(|error| format!("Cannot create {}: {error}", settings_path.display()))?;
        show_message(
            "Francium",
            &format!(
                "Default settings were created at:\n{}\n\nEdit that file, then launch Francium again.",
                settings_path.display()
            ),
            MB_ICONINFORMATION,
        );
        return Ok(());
    }

    let settings_text = fs::read_to_string(&settings_path)
        .map_err(|error| format!("Cannot read {}: {error}", settings_path.display()))?;
    let settings = parse_settings(&settings_text)
        .map_err(|error| format!("Invalid settings.toml: {error}"))?;
    let mut flags = read_flags(&app_dir.join("flags.txt"))?;
    if settings.aggressive {
        flags.extend(settings.aggressive_flags.iter().cloned());
    }

    let cli = parse_arguments(env::args_os().skip(1))?;
    if cli.benchmark_mode {
        flags.retain(|flag| flag != "--bench");
    }
    flags.extend(cli.flags.iter().cloned());

    for flag in &flags {
        if is_always_forbidden(flag) {
            return Err(format!("Refusing unsafe flag: {flag}"));
        }
        if is_opt_in_risky(flag) {
            if !settings.aggressive {
                return Err(format!(
                    "Refusing opt-in flag {flag}; set aggressive = true in settings.toml to allow it."
                ));
            }
            if !is_valid_aggressive_flag(flag) {
                return Err(format!("Invalid aggressive flag value: {flag}"));
            }
        }
    }

    let browser = find_helium(settings.helium_path.as_deref(), app_dir)?;
    let local_app_data = env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .ok_or_else(|| "LOCALAPPDATA is not set; cannot create the managed profile.".to_string())?;
    let launcher_data = local_app_data.join("Francium");
    fs::create_dir_all(&launcher_data).map_err(|error| {
        format!(
            "Cannot create launcher data directory {}: {error}",
            launcher_data.display()
        )
    })?;
    let managed_profile = launcher_data.join("profile");
    let prefs_path = app_dir.join("prefs.json");

    let profile = if let Some(override_path) = cli.profile_override.as_ref() {
        override_path.clone()
    } else {
        prepare_managed_profile(&managed_profile, &prefs_path)?
    };

    let final_flags = coalesce_disable_features(flags);
    let mut launch_args: Vec<OsString> = final_flags.iter().map(OsString::from).collect();
    let mut profile_arg = OsString::from("--user-data-dir=");
    profile_arg.push(profile.as_os_str());
    launch_args.push(profile_arg);
    launch_args.extend(cli.urls.iter().cloned());

    let child = Command::new(&browser)
        .args(&launch_args)
        .spawn()
        .map_err(|error| format!("Failed to launch {}: {error}", browser.display()))?;
    let pid = child.id();

    append_log(
        &launcher_data.join("launcher.log"),
        pid,
        &final_flags,
        &profile,
        &cli.urls,
    )?;

    if cli.benchmark_mode {
        hold_for_benchmark(child)?;
    }

    Ok(())
}

fn parse_settings(contents: &str) -> Result<Settings, String> {
    let mut settings = Settings::default();
    let mut section = String::new();
    let mut lines = contents.lines().enumerate().peekable();

    while let Some((line_number, raw_line)) = lines.next() {
        let line = strip_comment(raw_line).trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            section = line[1..line.len() - 1].trim().to_string();
            continue;
        }

        let (key, mut value) = line
            .split_once('=')
            .ok_or_else(|| format!("line {} has no '='", line_number + 1))?;
        let key = key.trim();
        value = value.trim();

        match (section.as_str(), key) {
            ("helium", "path") => {
                let path = parse_toml_string(value)
                    .map_err(|error| format!("line {}: {error}", line_number + 1))?;
                settings.helium_path = if path.trim().is_empty() {
                    None
                } else {
                    Some(path)
                };
            }
            ("launcher", "aggressive") => {
                settings.aggressive = match value {
                    "true" => true,
                    "false" => false,
                    _ => {
                        return Err(format!(
                            "line {}: aggressive must be true or false",
                            line_number + 1
                        ))
                    }
                };
            }
            ("aggressive_flags", "flags") => {
                let mut array = value.to_string();
                while !array.trim_end().ends_with(']') {
                    let (_, next_line) = lines.next().ok_or_else(|| {
                        format!("line {}: unterminated flags array", line_number + 1)
                    })?;
                    array.push('\n');
                    array.push_str(strip_comment(next_line).trim());
                }
                settings.aggressive_flags = parse_string_array(&array)
                    .map_err(|error| format!("line {}: {error}", line_number + 1))?;
            }
            _ => {}
        }
    }

    for flag in &settings.aggressive_flags {
        if !is_valid_aggressive_flag(flag) {
            return Err(format!(
                "aggressive_flags may contain only --renderer-process-limit=N or --in-process-gpu, not {flag}"
            ));
        }
    }

    Ok(settings)
}

fn parse_toml_string(value: &str) -> Result<String, String> {
    let value = value.trim();
    let mut chars = value.chars();
    let quote = chars
        .next()
        .ok_or_else(|| "expected a quoted string".to_string())?;
    if quote != '"' && quote != '\'' {
        return Err("expected a quoted string".to_string());
    }

    let mut output = String::new();
    let mut escaped = false;
    let mut closed = false;
    for character in chars {
        if quote == '"' && escaped {
            output.push(match character {
                'n' => '\n',
                'r' => '\r',
                't' => '\t',
                '"' => '"',
                '\\' => '\\',
                other => return Err(format!("unsupported escape sequence \\{other}")),
            });
            escaped = false;
        } else if quote == '"' && character == '\\' {
            escaped = true;
        } else if character == quote {
            closed = true;
            break;
        } else {
            output.push(character);
        }
    }

    if escaped || !closed {
        return Err("unterminated quoted string".to_string());
    }
    if !value.ends_with(quote) {
        return Err("unexpected text after quoted string".to_string());
    }
    Ok(output)
}

fn parse_string_array(value: &str) -> Result<Vec<String>, String> {
    let value = value.trim();
    if !value.starts_with('[') || !value.ends_with(']') {
        return Err("flags must be a quoted string array".to_string());
    }

    let chars: Vec<char> = value[1..value.len() - 1].chars().collect();
    let mut index = 0;
    let mut values = Vec::new();

    loop {
        while index < chars.len() && (chars[index].is_whitespace() || chars[index] == ',') {
            index += 1;
        }
        if index == chars.len() {
            break;
        }
        let quote = chars[index];
        if quote != '"' && quote != '\'' {
            return Err("array entries must be quoted strings".to_string());
        }
        index += 1;
        let mut value = String::new();
        let mut closed = false;
        while index < chars.len() {
            let character = chars[index];
            index += 1;
            if quote == '"' && character == '\\' {
                if index == chars.len() {
                    return Err("unterminated escape in flags array".to_string());
                }
                let escaped = chars[index];
                index += 1;
                value.push(match escaped {
                    'n' => '\n',
                    'r' => '\r',
                    't' => '\t',
                    '"' => '"',
                    '\\' => '\\',
                    other => return Err(format!("unsupported escape sequence \\{other}")),
                });
            } else if character == quote {
                closed = true;
                break;
            } else {
                value.push(character);
            }
        }
        if !closed {
            return Err("unterminated string in flags array".to_string());
        }
        values.push(value);
        while index < chars.len() && chars[index].is_whitespace() {
            index += 1;
        }
        if index < chars.len() && chars[index] != ',' {
            return Err("expected a comma between flags".to_string());
        }
    }

    Ok(values)
}

fn strip_comment(line: &str) -> &str {
    let mut quote = None;
    let mut escaped = false;
    for (index, character) in line.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if character == '\\' && quote == Some('"') {
            escaped = true;
        } else if Some(character) == quote {
            quote = None;
        } else if quote.is_none() && (character == '"' || character == '\'') {
            quote = Some(character);
        } else if quote.is_none() && character == '#' {
            return &line[..index];
        }
    }
    line
}

fn read_flags(path: &Path) -> Result<Vec<String>, String> {
    let contents = fs::read_to_string(path)
        .map_err(|error| format!("Cannot read {}: {error}", path.display()))?;
    let mut flags = Vec::new();
    for (line_number, raw_line) in contents.lines().enumerate() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if !line.starts_with("--") {
            return Err(format!(
                "{}:{} must contain a command-line flag beginning with '--'",
                path.display(),
                line_number + 1
            ));
        }
        if line.starts_with("--user-data-dir") || line == "--bench" {
            return Err(format!(
                "{}:{} is reserved for launcher operation",
                path.display(),
                line_number + 1
            ));
        }
        if is_opt_in_risky(line) {
            return Err(format!(
                "{}:{} is opt-in only and belongs in settings.toml [aggressive_flags]",
                path.display(),
                line_number + 1
            ));
        }
        if is_always_forbidden(line) {
            return Err(format!(
                "{}:{} is not allowed",
                path.display(),
                line_number + 1
            ));
        }
        flags.push(line.to_string());
    }
    Ok(flags)
}

fn parse_arguments<I>(arguments: I) -> Result<Arguments, String>
where
    I: Iterator<Item = OsString>,
{
    let mut args = arguments.peekable();
    let mut parsed = Arguments {
        flags: Vec::new(),
        urls: Vec::new(),
        profile_override: None,
        benchmark_mode: false,
    };

    while let Some(argument) = args.next() {
        let text = argument.to_string_lossy();
        if text == "--user-data-dir" {
            let next = args
                .next()
                .ok_or_else(|| "--user-data-dir requires a path value.".to_string())?;
            parsed.profile_override = Some(PathBuf::from(next));
            continue;
        }
        if let Some(path) = text.strip_prefix("--user-data-dir=") {
            if path.is_empty() {
                return Err("--user-data-dir requires a non-empty path.".to_string());
            }
            parsed.profile_override = Some(PathBuf::from(path));
            continue;
        }
        if text == "--bench" {
            parsed.benchmark_mode = true;
            continue;
        }
        if text.starts_with("--") {
            parsed.flags.push(text.into_owned());
        } else {
            parsed.urls.push(argument);
        }
    }

    if let Some(profile) = parsed.profile_override.as_ref() {
        if profile
            .file_name()
            .and_then(OsStr::to_str)
            .is_some_and(|name| name.to_ascii_lowercase().starts_with(BENCH_PROFILE_PREFIX))
        {
            parsed.benchmark_mode = true;
        }
    }
    Ok(parsed)
}

fn find_helium(configured: Option<&str>, app_dir: &Path) -> Result<PathBuf, String> {
    if let Some(path) = configured {
        let configured_path = PathBuf::from(path);
        let configured_path = if configured_path.is_absolute() {
            configured_path
        } else {
            app_dir.join(configured_path)
        };
        if configured_path.is_file() {
            return Ok(configured_path);
        }
    }

    let mut candidates = Vec::new();
    if let Some(local_app_data) = env::var_os("LOCALAPPDATA") {
        candidates.push(
            PathBuf::from(local_app_data)
                .join("imput")
                .join("Helium")
                .join("Application")
                .join("chrome.exe"),
        );
    }
    candidates.push(PathBuf::from(r"C:\Program Files\Helium\chrome.exe"));
    candidates.push(PathBuf::from(r"C:\Program Files (x86)\Helium\chrome.exe"));

    for candidate in candidates {
        if candidate.is_file() {
            return Ok(candidate);
        }
    }

    let configured = configured
        .map(|path| format!("\nConfigured path: {path}"))
        .unwrap_or_default();
    Err(format!(
        "Helium chrome.exe was not found. Install Helium or set [helium] path in settings.toml.{configured}"
    ))
}

fn prepare_managed_profile(profile: &Path, prefs: &Path) -> Result<PathBuf, String> {
    let is_new = !profile.exists();
    fs::create_dir_all(profile).map_err(|error| {
        format!(
            "Cannot create managed profile {}: {error}",
            profile.display()
        )
    })?;

    if is_new {
        let default_dir = profile.join("Default");
        fs::create_dir_all(&default_dir)
            .map_err(|error| format!("Cannot create {}: {error}", default_dir.display()))?;
        let preferences = default_dir.join("Preferences");
        if !preferences.exists() {
            fs::copy(prefs, &preferences).map_err(|error| {
                format!(
                    "Cannot copy {} to {}: {error}",
                    prefs.display(),
                    preferences.display()
                )
            })?;
        }
    }

    Ok(profile.to_path_buf())
}

fn coalesce_disable_features(flags: Vec<String>) -> Vec<String> {
    let mut output = Vec::new();
    let mut feature_index = None;
    let mut features = Vec::new();

    for flag in flags {
        if let Some(value) = flag.strip_prefix("--disable-features=") {
            if feature_index.is_none() {
                feature_index = Some(output.len());
                output.push(String::new());
            }
            for feature in value
                .split(',')
                .map(str::trim)
                .filter(|item| !item.is_empty())
            {
                if !features.iter().any(|existing: &String| existing == feature) {
                    features.push(feature.to_string());
                }
            }
        } else if !output.contains(&flag) {
            output.push(flag);
        }
    }

    if let Some(index) = feature_index {
        output[index] = format!("--disable-features={}", features.join(","));
    }
    output
}

fn is_opt_in_risky(flag: &str) -> bool {
    flag == "--in-process-gpu" || flag.starts_with("--renderer-process-limit")
}

fn is_valid_aggressive_flag(flag: &str) -> bool {
    flag == "--in-process-gpu"
        || flag
            .strip_prefix("--renderer-process-limit=")
            .and_then(|value| value.parse::<u32>().ok())
            .is_some_and(|value| value > 0)
}

fn is_always_forbidden(flag: &str) -> bool {
    let lower = flag.to_ascii_lowercase();
    let disables_isolation = lower
        .strip_prefix("--disable-features=")
        .map(|features| {
            features.split(',').any(|feature| {
                feature.trim().eq_ignore_ascii_case("siteperprocess")
                    || feature.trim().eq_ignore_ascii_case("isolateorigins")
            })
        })
        .unwrap_or(false);
    lower == "--no-sandbox"
        || lower.starts_with("--no-sandbox=")
        || lower.starts_with("--disable-site-isolation")
        || disables_isolation
}

fn append_log(
    path: &Path,
    pid: u32,
    flags: &[String],
    profile: &Path,
    urls: &[OsString],
) -> Result<(), String> {
    let mut all_flags = flags.to_vec();
    all_flags.push(format!("--user-data-dir={}", profile.to_string_lossy()));
    let flags = all_flags
        .iter()
        .map(|value| log_escape(value))
        .collect::<Vec<_>>()
        .join(" ");
    let urls = urls
        .iter()
        .map(|value| log_escape(&value.to_string_lossy()))
        .collect::<Vec<_>>()
        .join(" ");

    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|error| format!("Cannot open launch log {}: {error}", path.display()))?;
    writeln!(
        file,
        "{} | PID={} | FLAGS={} | URLS={}",
        local_timestamp(),
        pid,
        flags,
        urls
    )
    .map_err(|error| format!("Cannot write launch log {}: {error}", path.display()))
}

fn log_escape(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('|', "\\|")
        .replace('\r', "\\r")
        .replace('\n', "\\n")
}

fn local_timestamp() -> String {
    let mut time = WinSystemTime {
        year: 0,
        month: 0,
        day_of_week: 0,
        day: 0,
        hour: 0,
        minute: 0,
        second: 0,
        milliseconds: 0,
    };
    unsafe { GetLocalTime(&mut time) };
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03}",
        time.year, time.month, time.day, time.hour, time.minute, time.second, time.milliseconds
    )
}

fn hold_for_benchmark(mut child: Child) -> Result<(), String> {
    let child_pid = child.id();
    let deadline = SystemTime::now() + Duration::from_secs(60);

    loop {
        if find_visible_window(child_pid) {
            show_message(
                "Francium benchmark capture",
                "The browser window is ready. This dialog keeps the launcher visible for bench.ps1; the script will close it after sampling.",
                MB_ICONINFORMATION,
            );
            return Ok(());
        }
        if let Some(status) = child
            .try_wait()
            .map_err(|error| format!("Cannot monitor Helium during benchmark: {error}"))?
        {
            return Err(format!(
                "Helium exited before showing a window (status {status})."
            ));
        }
        if SystemTime::now() >= deadline {
            return Err("Helium did not show a window within 60 seconds.".to_string());
        }
        thread::sleep(Duration::from_millis(25));
    }
}

fn find_visible_window(target_pid: u32) -> bool {
    let mut search = WindowSearch {
        target_pid,
        found: false,
    };
    unsafe {
        EnumWindows(
            enum_window_callback,
            &mut search as *mut WindowSearch as isize,
        );
    }
    search.found
}

extern "system" fn enum_window_callback(window: isize, parameter: isize) -> i32 {
    let search = unsafe { &mut *(parameter as *mut WindowSearch) };
    let mut process_id = 0u32;
    unsafe {
        GetWindowThreadProcessId(window, &mut process_id);
    }
    if process_id == search.target_pid && unsafe { IsWindowVisible(window) } != 0 {
        search.found = true;
        0
    } else {
        1
    }
}

fn show_message(title: &str, message: &str, icon: u32) {
    let title: Vec<u16> = title.encode_utf16().chain(Some(0)).collect();
    let message: Vec<u16> = message.encode_utf16().chain(Some(0)).collect();
    unsafe {
        MessageBoxW(0, message.as_ptr(), title.as_ptr(), MB_OK | icon);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_supplied_toml_and_multiline_aggressive_flags() {
        let parsed = parse_settings(
            "[helium]\npath = 'C:\\Browsers\\chrome.exe'\n\
             [launcher]\naggressive = true\n\
             [aggressive_flags]\nflags = [\n\
               \"--renderer-process-limit=3\",\n\
               \"--in-process-gpu\",\n\
             ]\n",
        )
        .expect("valid settings");
        assert_eq!(
            parsed.helium_path.as_deref(),
            Some(r"C:\Browsers\chrome.exe")
        );
        assert!(parsed.aggressive);
        assert_eq!(parsed.aggressive_flags.len(), 2);
    }

    #[test]
    fn combines_duplicate_feature_switches() {
        let merged = coalesce_disable_features(vec![
            "--disable-features=BackForwardCache".to_string(),
            "--no-pings".to_string(),
            "--disable-features=SpareRendererForSitePerProcess,BackForwardCache".to_string(),
        ]);
        assert_eq!(
            merged,
            vec![
                "--disable-features=BackForwardCache,SpareRendererForSitePerProcess",
                "--no-pings"
            ]
        );
    }

    #[test]
    fn user_data_dir_is_consumed_and_urls_are_preserved() {
        let parsed = parse_arguments(
            [
                OsString::from("--bench"),
                OsString::from("--user-data-dir=C:\\temp\\bench-profile-a"),
                OsString::from("--no-first-run"),
                OsString::from("https://example.test"),
            ]
            .into_iter(),
        )
        .expect("valid arguments");
        assert!(parsed.benchmark_mode);
        assert_eq!(
            parsed.profile_override.as_deref(),
            Some(Path::new(r"C:\temp\bench-profile-a"))
        );
        assert_eq!(parsed.flags, vec!["--no-first-run"]);
        assert_eq!(parsed.urls, vec![OsString::from("https://example.test")]);
    }

    #[test]
    fn blocks_security_disabling_switches() {
        assert!(is_always_forbidden("--no-sandbox"));
        assert!(is_always_forbidden("--disable-features=SitePerProcess"));
        assert!(!is_always_forbidden("--disable-features=BackForwardCache"));
    }

    #[test]
    fn validates_aggressive_flags() {
        assert!(is_valid_aggressive_flag("--renderer-process-limit=3"));
        assert!(is_valid_aggressive_flag("--in-process-gpu"));
        assert!(!is_valid_aggressive_flag("--renderer-process-limit=0"));
        assert!(!is_valid_aggressive_flag("--renderer-process-limit=bad"));
    }
}
