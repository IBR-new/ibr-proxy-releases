#[cfg(target_os = "macos")]
pub fn scan_macos_apps() -> Vec<super::ScannedApp> {
    use base64::engine::general_purpose::STANDARD;
    use base64::Engine;
    use directories::BaseDirs;
    use ibr_proxy_shared::models::AppSource;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    use super::{build_selected_app, fnv1a_64, ScannedApp};

    let cache_dir = BaseDirs::new()
        .map(|b| b.cache_dir().join("su.increase.ibr-proxy").join("icons"))
        .unwrap_or_else(|| std::env::temp_dir().join("ibr-proxy-icons"));
    let _ = std::fs::create_dir_all(&cache_dir);

    let mut dirs = vec![PathBuf::from("/Applications")];
    if let Ok(home) = std::env::var("HOME") {
        dirs.push(PathBuf::from(home).join("Applications"));
    }

    let mut apps = Vec::new();
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let is_app = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("app"))
                .unwrap_or(false);
            if !is_app || !path.is_dir() {
                continue;
            }
            let fallback_name = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .trim()
                .to_string();
            if fallback_name.is_empty() || fallback_name.eq_ignore_ascii_case("IBR Proxy") {
                continue;
            }

            let plist_path = path.join("Contents").join("Info.plist");
            let display_name = read_plist_string(&plist_path, "CFBundleDisplayName")
                .or_else(|| read_plist_string(&plist_path, "CFBundleName"))
                .unwrap_or(fallback_name);

            let executable = read_plist_string(&plist_path, "CFBundleExecutable");
            let target_path = match executable {
                Some(exec) => path.join("Contents").join("MacOS").join(exec),
                None => path.clone(),
            };

            let exe_str = target_path.to_string_lossy().into_owned();
            let selected = build_selected_app(&display_name, &exe_str, AppSource::Scanner);

            let icon_data_url = extract_macos_icon_png(&path, &plist_path, &cache_dir)
                .map(|bytes| format!("data:image/png;base64,{}", STANDARD.encode(bytes)));

            apps.push(ScannedApp {
                id: selected.id,
                display_name: selected.display_name,
                exe_path: selected.exe_path,
                process_name: selected.process_name,
                install_dir_regex: selected.install_dir_regex,
                match_mode: selected.match_mode,
                icon_data_url,
            });
        }
    }

    apps.sort_by(|a, b| {
        a.display_name
            .to_ascii_lowercase()
            .cmp(&b.display_name.to_ascii_lowercase())
    });

    fn read_plist_string(plist_path: &Path, key: &str) -> Option<String> {
        let out = Command::new("/usr/libexec/PlistBuddy")
            .args(["-c", &format!("Print :{key}"), &plist_path.to_string_lossy()])
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        let val = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if val.is_empty() {
            None
        } else {
            Some(val)
        }
    }

    fn extract_macos_icon_png(
        app_bundle: &Path,
        plist_path: &Path,
        cache_dir: &Path,
    ) -> Option<Vec<u8>> {
        let hash = fnv1a_64(&app_bundle.to_string_lossy().to_ascii_lowercase());
        let cache_png = cache_dir.join(format!("{hash:016x}.png"));
        if let Ok(cached) = std::fs::read(&cache_png) {
            if !cached.is_empty() {
                return Some(cached);
            }
        }

        let mut icon_name = read_plist_string(plist_path, "CFBundleIconFile")?;
        if !icon_name.ends_with(".icns") {
            icon_name.push_str(".icns");
        }
        let icns_path = app_bundle.join("Contents").join("Resources").join(&icon_name);
        if !icns_path.is_file() {
            return None;
        }

        let status = Command::new("/usr/bin/sips")
            .args([
                "-s",
                "format",
                "png",
                "-Z",
                "64",
                &icns_path.to_string_lossy(),
                "--out",
                &cache_png.to_string_lossy(),
            ])
            .output()
            .ok()?;
        if !status.status.success() {
            return None;
        }
        std::fs::read(&cache_png).ok()
    }

    apps
}
