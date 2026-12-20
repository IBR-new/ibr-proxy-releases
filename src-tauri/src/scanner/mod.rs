pub mod macos;
pub mod windows;

use ibr_proxy_shared::models::{AppSource, MatchMode, SelectedApp};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScannedApp {
    pub id: String,
    pub display_name: String,
    pub exe_path: String,
    pub process_name: String,
    pub install_dir_regex: Option<String>,
    pub match_mode: MatchMode,
    pub icon_data_url: Option<String>,
}

/// Shared system directories where generating a folder-level `process_path_regex` is STRICTLY FORBIDDEN
/// (Edge Case #6 in docs/TZ.md — otherwise selecting e.g. `C:\Windows\System32\curl.exe` would proxy the entire OS).
const FORBIDDEN_WINDOWS_DIRS: &[&str] = &[
    "c:\\windows",
    "c:\\windows\\system32",
    "c:\\windows\\syswow64",
    "c:\\program files",
    "c:\\program files (x86)",
    "c:\\program files\\windowsapps",
    "c:\\programdata",
    "c:\\",
];

const FORBIDDEN_UNIX_DIRS: &[&str] = &[
    "/",
    "/bin",
    "/sbin",
    "/usr",
    "/usr/bin",
    "/usr/sbin",
    "/usr/local",
    "/usr/local/bin",
    "/opt/homebrew",
    "/opt/homebrew/bin",
    "/applications",
    "/system",
    "/system/library",
];

fn normalize_dir_key(path: &str) -> String {
    path.trim()
        .trim_end_matches(['\\', '/'])
        .to_ascii_lowercase()
}

pub fn is_shared_system_dir(dir: &str) -> bool {
    let norm = normalize_dir_key(dir);
    if norm.is_empty() {
        return true;
    }
    if FORBIDDEN_WINDOWS_DIRS.contains(&norm.as_str())
        || FORBIDDEN_UNIX_DIRS.contains(&norm.as_str())
    {
        return true;
    }
    if norm.ends_with("\\microsoft\\windowsapps")
        || norm.ends_with("\\appdata\\local")
        || norm.ends_with("\\appdata\\local\\programs")
        || norm.ends_with("\\appdata\\roaming")
        || norm.ends_with("\\desktop")
        || norm.ends_with("\\downloads")
    {
        return true;
    }
    if let Ok(profile) = std::env::var("USERPROFILE") {
        if norm == normalize_dir_key(&profile) {
            return true;
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        let h = normalize_dir_key(&home);
        if norm == h || norm == format!("{h}/applications") || norm == format!("{h}/.local/bin") {
            return true;
        }
    }
    false
}

/// Computes a dedicated application root directory for `process_path_regex`, or `None` if the binary
/// lives in a shared system folder (forcing `MatchMode::ExactExe`).
pub fn compute_dedicated_app_dir_regex(exe_path: &str) -> (MatchMode, Option<String>) {
    let trimmed = exe_path.trim();
    let is_windows_path = trimmed.contains('\\') || trimmed.get(1..2) == Some(":");

    if !is_windows_path {
        // macOS `.app` bundle handling: `/Applications/Cursor.app/Contents/MacOS/Cursor` -> `/Applications/Cursor.app`
        if let Some(app_idx) = trimmed.to_ascii_lowercase().find(".app/") {
            let bundle_dir = &trimmed[..app_idx + 4];
            let escaped = regex::escape(bundle_dir);
            return (MatchMode::DirAndExe, Some(format!("^{escaped}/.*$")));
        }
        if trimmed.to_ascii_lowercase().ends_with(".app") {
            let escaped = regex::escape(trimmed);
            return (MatchMode::DirAndExe, Some(format!("^{escaped}/.*$")));
        }
        let parent = Path::new(trimmed)
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        if is_shared_system_dir(&parent) {
            return (MatchMode::ExactExe, None);
        }
        let clean = parent.trim_end_matches('/');
        let escaped = regex::escape(clean);
        return (MatchMode::DirAndExe, Some(format!("^{escaped}/.*$")));
    }

    // Windows path handling
    let normalized = trimmed.replace('/', "\\");
    let mut dir = match normalized.rfind('\\') {
        Some(idx) => normalized[..idx].to_string(),
        None => return (MatchMode::ExactExe, None),
    };

    if is_shared_system_dir(&dir) {
        return (MatchMode::ExactExe, None);
    }

    // Walk up one level past common inner bin folders (`\bin`, `\Application`, `\app-1.2.3`)
    // ONLY if the parent is still a dedicated app folder (not a shared root like Program Files or Programs).
    if let Some(last_sep) = dir.rfind('\\') {
        let leaf = dir[last_sep + 1..].to_ascii_lowercase();
        let parent = &dir[..last_sep];
        let is_inner_subdir = matches!(leaf.as_str(), "bin" | "application" | "app" | "win64" | "x64")
            || leaf.starts_with("app-");
        if is_inner_subdir && !is_shared_system_dir(parent) {
            dir = parent.to_string();
        }
    }

    let clean = dir.trim_end_matches('\\');
    if is_shared_system_dir(clean) {
        return (MatchMode::ExactExe, None);
    }
    let escaped = regex::escape(clean);
    (MatchMode::DirAndExe, Some(format!("(?i)^{escaped}\\\\.*$")))
}

pub fn build_selected_app(display_name: &str, exe_path: &str, source: AppSource) -> SelectedApp {
    let trimmed = exe_path.trim();
    let process_name = trimmed
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(trimmed)
        .to_string();
    let (match_mode, install_dir_regex) = compute_dedicated_app_dir_regex(trimmed);
    let os = if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "other"
    }
    .to_string();

    let id = format!("app-{:016x}", fnv1a_64(&trimmed.to_ascii_lowercase()));

    SelectedApp {
        id,
        display_name: display_name.trim().to_string(),
        os,
        exe_path: trimmed.to_string(),
        process_name,
        install_dir_regex,
        match_mode,
        source,
    }
}

pub fn fnv1a_64(s: &str) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in s.as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

pub fn scan_installed_apps() -> Vec<ScannedApp> {
    #[cfg(windows)]
    {
        windows::scan_windows_apps()
    }
    #[cfg(target_os = "macos")]
    {
        macos::scan_macos_apps()
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use regex::Regex;

    #[test]
    fn system_dir_guard_forces_exact_exe() {
        let app = build_selected_app("curl", r"C:\Windows\System32\curl.exe", AppSource::Manual);
        assert_eq!(app.match_mode, MatchMode::ExactExe);
        assert!(app.install_dir_regex.is_none());

        let unix = build_selected_app("curl", "/usr/bin/curl", AppSource::Manual);
        assert_eq!(unix.match_mode, MatchMode::ExactExe);
        assert!(unix.install_dir_regex.is_none());
    }

    #[test]
    fn dedicated_app_folder_captures_child_helpers() {
        let cursor = build_selected_app(
            "Cursor",
            r"C:\Users\Test\AppData\Local\Programs\cursor\Cursor.exe",
            AppSource::Scanner,
        );
        assert_eq!(cursor.match_mode, MatchMode::DirAndExe);
        let re_str = cursor.install_dir_regex.expect("expected regex");
        let re = Regex::new(&re_str).unwrap();
        assert!(re.is_match(r"C:\Users\Test\AppData\Local\Programs\cursor\resources\app\node.exe"));
        assert!(!re.is_match(r"C:\Users\Test\AppData\Local\Programs\OtherApp\app.exe"));

        let mac = build_selected_app(
            "Cursor",
            "/Applications/Cursor.app/Contents/MacOS/Cursor",
            AppSource::Scanner,
        );
        assert_eq!(mac.match_mode, MatchMode::DirAndExe);
        let mre = Regex::new(mac.install_dir_regex.as_deref().unwrap()).unwrap();
        assert!(mre.is_match("/Applications/Cursor.app/Contents/Frameworks/Cursor Helper.app/Contents/MacOS/Cursor Helper"));
        assert!(!mre.is_match("/Applications/Safari.app/Contents/MacOS/Safari"));
    }

    #[test]
    fn msix_package_folder_creates_package_scoped_regex() {
        let chatgpt = build_selected_app(
            "ChatGPT",
            r"C:\Program Files\WindowsApps\OpenAI.Codex_26.1215.5372.0_x64__2p2nqsd0c76g0\app\ChatGPT.exe",
            AppSource::Scanner,
        );
        assert_eq!(chatgpt.match_mode, MatchMode::DirAndExe);
        assert_eq!(chatgpt.process_name, "ChatGPT.exe");
        let re = Regex::new(chatgpt.install_dir_regex.as_deref().unwrap()).unwrap();
        assert!(re.is_match(
            r"C:\Program Files\WindowsApps\OpenAI.Codex_26.1215.5372.0_x64__2p2nqsd0c76g0\app\resources\codex.exe"
        ));
        assert!(!re.is_match(
            r"C:\Program Files\WindowsApps\OtherVendor.App_1.0_x64__abcd\app\Other.exe"
        ));

        let direct_under_windowsapps = build_selected_app(
            "Stub",
            r"C:\Program Files\WindowsApps\Stub.exe",
            AppSource::Manual,
        );
        assert_eq!(direct_under_windowsapps.match_mode, MatchMode::ExactExe);
        assert!(direct_under_windowsapps.install_dir_regex.is_none());
    }
}
