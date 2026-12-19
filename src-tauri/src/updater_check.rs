use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::time::Duration;

const RELEASES_API_URL: &str = "https://api.github.com/repos/IBR-new/ibr-proxy-releases/releases/latest";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateInfo {
    pub current_version: String,
    pub latest_version: String,
    pub release_url: String,
}

#[derive(Debug, Deserialize)]
struct GithubRelease {
    tag_name: String,
    html_url: String,
}

pub fn parse_semver(tag: &str) -> Option<(u64, u64, u64)> {
    let clean = tag.trim().trim_start_matches(['v', 'V']);
    let main_part = clean.split('-').next()?;
    let mut parts = main_part.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    Some((major, minor, patch))
}

pub fn is_newer_version(current: &str, latest: &str) -> bool {
    match (parse_semver(current), parse_semver(latest)) {
        (Some(cur), Some(lat)) => lat > cur,
        _ => false,
    }
}

#[tauri::command]
pub async fn check_for_updates() -> Result<Option<UpdateInfo>, String> {
    // The startup preference is checked by the caller. Manual checks always run.
    let current_version = env!("CARGO_PKG_VERSION").to_string();
    let resp = Client::builder()
        .timeout(Duration::from_secs(12))
        .user_agent(format!("IBR-Proxy/{current_version}"))
        .build()
        .map_err(|_| "Не удалось создать HTTP-клиент")?
        .get(RELEASES_API_URL).send().await
        .map_err(|e| if e.is_timeout() { "GitHub не ответил за 12 секунд" }
            else { "Нет соединения с GitHub. Проверьте сеть и повторите попытку" })?;
    if !resp.status().is_success() {
        return Err(format!("Ошибка GitHub (HTTP {})", resp.status().as_u16()));
    }
    let release = resp.json::<GithubRelease>().await
        .map_err(|_| "Не удалось прочитать данные релиза GitHub")?;
    if parse_semver(&release.tag_name).is_none() ||
        !release.html_url.starts_with("https://github.com/IBR-new/ibr-proxy-releases/releases/") {
        return Err("Некорректная версия или ссылка на релиз GitHub".into());
    }

    if is_newer_version(&current_version, &release.tag_name) {
        Ok(Some(UpdateInfo {
            current_version,
            latest_version: release.tag_name.trim_start_matches(['v', 'V']).to_string(),
            release_url: release.html_url,
        }))
    } else {
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_semver_versions_correctly() {
        assert!(is_newer_version("0.1.0", "v0.2.0"));
        assert!(is_newer_version("0.1.0", "0.1.1"));
        assert!(is_newer_version("0.9.9", "v1.0.0"));
        assert!(!is_newer_version("0.1.0", "v0.1.0"));
        assert!(!is_newer_version("0.2.0", "v0.1.9"));
    }
}
