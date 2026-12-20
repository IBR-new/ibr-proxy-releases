use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::time::Duration;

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
    assets: Vec<Asset>,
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
    fn installer_is_bound_to_version_and_platform() {
        assert!(installer_name("../0.1.2").is_err());
        assert!(installer_name("0.1.2/other").is_err());
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        assert_eq!(
            installer_name("0.1.2").unwrap(),
            "IBR.Proxy_0.1.2_aarch64.dmg"
        );
    }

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

#[derive(Debug, Deserialize)]
struct Asset {
    name: String,
    size: u64,
    digest: Option<String>,
}

fn installer_name(version: &str) -> Result<String, String> {
    if parse_semver(version).is_none() || !version.bytes().all(|b| b.is_ascii_digit() || b == b'.')
    {
        return Err("Неверный номер версии".into());
    }
    let suffix = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => "aarch64.dmg",
        ("macos", "x86_64") => "x64.dmg",
        ("windows", "x86_64") => "x64-setup.exe",
        _ => return Err("Для этой платформы нет установщика".into()),
    };
    Ok(format!("IBR.Proxy_{version}_{suffix}"))
}

#[tauri::command]
pub async fn download_update(
    version: String,
    progress: tauri::ipc::Channel<u32>,
) -> Result<String, String> {
    let release = latest_release().await?;
    if !is_newer_version(env!("CARGO_PKG_VERSION"), &version)
        || release.tag_name != format!("v{version}")
    {
        return Err("Релиз изменился. Повторите проверку обновлений.".into());
    }
    let dirs = directories::UserDirs::new().ok_or("Нет доступа к папке пользователя")?;
    let dir = dirs.download_dir().ok_or("Папка загрузок не найдена")?;
    let path = fetch_installer(release, &version, dir, |n| {
        let _ = progress.send(n);
    })
    .await?;
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("/usr/bin/open")
        .arg("-R")
        .arg(&path)
        .spawn();
    #[cfg(windows)]
    let _ = std::process::Command::new("explorer.exe")
        .arg(format!("/select,{}", path.display()))
        .spawn();
    Ok(path.display().to_string())
}

async fn fetch_installer(
    release: GithubRelease,
    version: &str,
    dir: &std::path::Path,
    progress: impl Fn(u32),
) -> Result<std::path::PathBuf, String> {
    use sha2::{Digest, Sha256};
    use tokio::io::AsyncWriteExt;
    let name = installer_name(version)?;
    let asset = release
        .assets
        .iter()
        .find(|a| a.name == name)
        .ok_or("Установщик ещё не опубликован")?;
    let digest = asset
        .digest
        .as_deref()
        .and_then(|d| d.strip_prefix("sha256:"))
        .ok_or("GitHub не вернул SHA-256")?;
    if asset.size == 0 || asset.size > 512 * 1024 * 1024 {
        return Err("Некорректный размер установщика".into());
    }
    let url = format!(
        "https://github.com/IBR-new/ibr-proxy-releases/releases/download/v{version}/{name}"
    );
    let mut response = Client::builder()
        .https_only(true)
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(45))
        .build()
        .map_err(|_| "Ошибка HTTP-клиента")?
        .get(url)
        .send()
        .await
        .map_err(|_| "Не удалось подключиться к GitHub")?;
    if !response.status().is_success() {
        return Err(format!("Ошибка загрузки HTTP {}", response.status()));
    }
    let id = uuid::Uuid::new_v4();
    let tmp = dir.join(format!(".ibr-{id}.part"));
    let mut file = tokio::fs::File::create_new(&tmp)
        .await
        .map_err(|e| format!("Нет доступа к загрузкам. {e}"))?;
    let result = async {
        let mut hash = Sha256::new();
        let mut size = 0;
        let mut last = 0;
        while let Some(chunk) = response.chunk().await.map_err(|_| "Загрузка прервалась")?
        {
            size += chunk.len() as u64;
            if size > asset.size {
                return Err("Размер файла не совпадает".to_string());
            }
            file.write_all(&chunk).await.map_err(|e| e.to_string())?;
            hash.update(&chunk);
            let percent = (size * 100 / asset.size) as u32;
            if percent != last {
                progress(percent);
                last = percent;
            }
        }
        file.sync_all().await.map_err(|e| e.to_string())?;
        drop(file);
        if size != asset.size
            || hash
                .finalize()
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>()
                != digest
        {
            return Err("Проверка SHA-256 не пройдена. Файл удалён.".into());
        }
        let mut path = dir.join(&name);
        if path.exists() {
            path = dir.join(format!("{id}-{name}"));
        }
        tokio::fs::hard_link(&tmp, &path)
            .await
            .map_err(|e| format!("Не удалось сохранить файл. {e}"))?;
        Ok(path)
    }
    .await;
    let _ = tokio::fs::remove_file(tmp).await;
    result
}
