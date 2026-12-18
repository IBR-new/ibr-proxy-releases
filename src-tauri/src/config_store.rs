use directories::BaseDirs;
use ibr_proxy_shared::models::AppConfig;
use std::fs;
use std::path::{Path, PathBuf};

pub const APP_QUALIFIER_DIR: &str = "su.increase.ibr-proxy";

pub fn default_config_path() -> Result<PathBuf, String> {
    let base = BaseDirs::new().ok_or_else(|| "Не удалось определить папку настроек ОС".to_string())?;
    Ok(base.config_dir().join(APP_QUALIFIER_DIR).join("config.json"))
}

pub fn load_config_from(path: &Path) -> Result<AppConfig, String> {
    if !path.exists() {
        return Ok(AppConfig::default());
    }
    let content = fs::read_to_string(path)
        .map_err(|e| format!("Не удалось прочитать config.json: {e}"))?;
    serde_json::from_str::<AppConfig>(&content)
        .map_err(|e| format!("Файл настроек повреждён: {e}"))
}

pub fn save_config_to(path: &Path, config: &AppConfig) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Не удалось создать папку настроек: {e}"))?;
    }
    let json = serde_json::to_string_pretty(config)
        .map_err(|e| format!("Ошибка сериализации настроек: {e}"))?;
    let tmp_path = path.with_extension("json.tmp");
    fs::write(&tmp_path, json)
        .map_err(|e| format!("Не удалось записать временный config.json.tmp: {e}"))?;

    if let Err(rename_err) = fs::rename(&tmp_path, path) {
        // Fallback on Windows if destination file is locked momentarily
        let _ = fs::remove_file(path);
        fs::rename(&tmp_path, path)
            .map_err(|e| format!("Не удалось сохранить config.json ({rename_err} / {e})"))?;
    }
    Ok(())
}

pub fn load_config() -> Result<AppConfig, String> {
    let path = default_config_path()?;
    load_config_from(&path)
}

pub fn save_config(config: &AppConfig) -> Result<(), String> {
    let path = default_config_path()?;
    save_config_to(&path, config)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ibr_proxy_shared::models::{ProxyProfile, ProxyProtocol};

    #[test]
    fn config_roundtrip_contains_no_secret_fields() {
        let dir = std::env::temp_dir().join(format!("ibr-cfg-test-{}", uuid::Uuid::new_v4()));
        let path = dir.join("config.json");

        let mut cfg = AppConfig::default();
        cfg.active_profile_id = Some("p1".into());
        cfg.profiles.push(ProxyProfile {
            id: "p1".into(),
            name: "NL Test".into(),
            protocol: ProxyProtocol::Socks5,
            host: "185.22.33.44".into(),
            port: 8000,
            username: Some("alice".into()),
            has_secret: true,
            udp_supported: true,
            transport_params: None,
            last_check: None,
        });

        save_config_to(&path, &cfg).unwrap();
        let raw = fs::read_to_string(&path).unwrap();
        assert!(!raw.contains("\"password\""));
        assert!(!raw.contains("\"uuid\""));
        assert!(!raw.contains("\"private_key\""));

        let loaded = load_config_from(&path).unwrap();
        assert_eq!(loaded, cfg);

        let _ = fs::remove_dir_all(&dir);
    }
}
