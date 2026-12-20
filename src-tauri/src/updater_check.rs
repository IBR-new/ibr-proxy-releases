use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::time::Duration;
use tauri::Manager;
use tauri_plugin_updater::UpdaterExt;

const RELEASES_API_URL: &str =
    "https://api.github.com/repos/IBR-new/ibr-proxy-releases/releases/latest";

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
    assets: Vec<serde_json::Value>,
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
    let release = latest_release().await?;
    let current_version = env!("CARGO_PKG_VERSION").to_string();
    if is_newer_version(&current_version, &release.tag_name) {
        if !release.assets.iter().any(|a| a["name"] == "latest.json") {
            return Err(
                "Подписанное обновление ещё не опубликовано. Повторите проверку позже.".into(),
            );
        }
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

async fn latest_release() -> Result<GithubRelease, String> {
    // The startup preference is checked by the caller. Manual checks always run.
    let current_version = env!("CARGO_PKG_VERSION").to_string();
    let resp = Client::builder()
        .timeout(Duration::from_secs(12))
        .user_agent(format!("IBR-Proxy/{current_version}"))
        .build()
        .map_err(|_| "Не удалось создать HTTP-клиент")?
        .get(RELEASES_API_URL)
        .send()
        .await
        .map_err(|e| {
            if e.is_timeout() {
                "GitHub не ответил за 12 секунд"
            } else {
                "Нет соединения с GitHub. Проверьте сеть и повторите попытку"
            }
        })?;
    if !resp.status().is_success() {
        return Err(format!("Ошибка GitHub (HTTP {})", resp.status().as_u16()));
    }
    let release = resp
        .json::<GithubRelease>()
        .await
        .map_err(|_| "Не удалось прочитать данные релиза GitHub")?;
    if parse_semver(&release.tag_name).is_none()
        || !release
            .html_url
            .starts_with("https://github.com/IBR-new/ibr-proxy-releases/releases/")
    {
        return Err("Некорректная версия или ссылка на релиз GitHub".into());
    }

    Ok(release)
}

static INSTALL_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn expected_url(version: &str) -> Result<String, String> {
    if !version.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        || !is_newer_version(env!("CARGO_PKG_VERSION"), version)
    {
        return Err("Версия обновления не подходит.".into());
    }
    let suffix = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => "aarch64.app.tar.gz",
        ("macos", "x86_64") => "x64.app.tar.gz",
        ("windows", "x86_64") => "x64-setup.exe",
        _ => return Err("Для этой платформы автоустановка недоступна.".into()),
    };
    Ok(format!("https://github.com/IBR-new/ibr-proxy-releases/releases/download/v{version}/IBR.Proxy_{version}_{suffix}"))
}

#[tauri::command]
pub async fn install_update(
    app: tauri::AppHandle,
    version: String,
    progress: tauri::ipc::Channel<u32>,
) -> Result<(), String> {
    use crate::commands::profiles::AppState;
    use ibr_proxy_shared::ipc::{ServiceRequest, ServiceResponse};
    use ibr_proxy_shared::models::TunnelState;

    let _install = INSTALL_LOCK
        .try_lock()
        .map_err(|_| "Обновление уже выполняется.")?;
    let expected = expected_url(&version)?;
    #[cfg(target_os = "macos")]
    {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        if !exe.ends_with("Contents/MacOS/ibr-proxy")
            || exe.starts_with("/Volumes")
            || exe
                .components()
                .any(|c| c.as_os_str() == "AppTranslocation")
        {
            return Err("Установите IBR Proxy в папку «Программы» и запустите оттуда.".into());
        }
    }
    let mut update = app
        .updater_builder()
        .timeout(Duration::from_secs(25))
        .build()
        .map_err(|e| format!("Не удалось подготовить обновление. {e}"))?
        .check()
        .await
        .map_err(|e| format!("Не удалось проверить пакет обновления. {e}"))?
        .ok_or("Обновление больше не доступно.")?;
    if update.version != version || update.download_url.as_str() != expected {
        return Err("Версия или адрес пакета изменились. Повторите проверку обновлений.".into());
    }
    update.timeout = Some(Duration::from_secs(1800));
    let mut received = 0u64;
    let mut last = 0;
    let bytes = update
        .download(
            |chunk, total| {
                received += chunk as u64;
                if let Some(size) = total.filter(|v| *v > 0) {
                    let percent = ((received * 100 / size).min(99)) as u32;
                    if percent > last {
                        last = percent;
                        let _ = progress.send(percent);
                    }
                }
            },
            || {
                let _ = progress.send(100);
            },
        )
        .await
        .map_err(|e| format!("Не удалось скачать пакет или проверить его подпись. {e}"))?;

    // Only interrupt connections after the signed payload has been verified.
    let state = app.state::<AppState>();
    let mut routes = state.app_routes.lock().await;
    let status = crate::ipc_client::query_status_or_missing().await;
    if matches!(
        status.state,
        TunnelState::Connecting | TunnelState::Stopping
    ) {
        return Err("Дождитесь переключения прокси и повторите обновление.".into());
    }
    if matches!(status.state, TunnelState::Active | TunnelState::Degraded) {
        let _ = progress.send(101);
        match crate::ipc_client::send_request(ServiceRequest::StopTunnel).await? {
            ServiceResponse::Status(s) if s.state == TunnelState::Disconnected => {
                *state.tunnel_status.write().await = s;
            }
            _ => return Err("Не удалось остановить туннель. Обновление отменено.".into()),
        }
    }
    state.gateway.stop().await;
    routes.clear();
    let _ = progress.send(102);
    tauri::async_runtime::spawn_blocking(move || update.install(bytes))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("Установка не завершена. Прокси остановлен. {e}"))?;
    // The Windows NSIS updater exits and relaunches the app itself.
    #[cfg(target_os = "macos")]
    app.request_restart();
    Ok(())
}
