use ibr_proxy_shared::models::{
    AppConfig, AppSettings, ProfileSecret, ProxyCheckResult, ProxyProfile, ProxyProtocol,
    TransportParams, TunnelStatusPayload,
};
use ibr_proxy_shared::proxy_parser::parse_proxy_input;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, State};
use tauri_plugin_autostart::ManagerExt;
use tokio::sync::RwLock;

use crate::commands::tunnel;
use crate::launcher::{GatewayStatus, LocalGateway};
use crate::scanner::ScannedApp;
use crate::{config_store, ipc_client, keyring_store, prober, tray};

pub struct AppState {
    pub config: RwLock<AppConfig>,
    pub tunnel_status: RwLock<TunnelStatusPayload>,
    pub scanned_apps_cache: RwLock<Vec<ScannedApp>>,
    pub gateway: LocalGateway,
    pub app_routes: tokio::sync::Mutex<std::collections::BTreeSet<String>>,
}

impl AppState {
    pub fn load_initial() -> Self {
        let cfg = config_store::load_config().unwrap_or_default();
        Self {
            config: RwLock::new(cfg),
            tunnel_status: RwLock::new(TunnelStatusPayload::default()),
            scanned_apps_cache: RwLock::new(Vec::new()),
            gateway: LocalGateway::default(),
            app_routes: Default::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct BootstrapPayload {
    pub config: AppConfig,
    pub tunnel_status: TunnelStatusPayload,
    pub gateway_status: GatewayStatus,
    pub singbox_ready: bool,
    pub app_version: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ParsedProxyPreview {
    pub name: String,
    pub protocol: ProxyProtocol,
    pub host: String,
    pub port: u16,
    pub username: Option<String>,
    pub has_secret: bool,
    pub needs_protocol_probe: bool,
    pub transport_params: Option<TransportParams>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SaveProfilePayload {
    pub id: Option<String>,
    pub raw_input: Option<String>,
    pub name: Option<String>,
    pub protocol: Option<ProxyProtocol>,
    pub host: Option<String>,
    pub port: Option<u16>,
    pub username: Option<String>,
    pub password_or_uuid: Option<String>,
    pub transport_params: Option<TransportParams>,
    pub auto_probe_protocol: Option<bool>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SaveProfileResponse {
    pub config: AppConfig,
    pub saved_profile_id: String,
}

#[tauri::command]
pub async fn get_app_bootstrap(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<BootstrapPayload, String> {
    let config = state.config.read().await.clone();
    let tunnel_status = ipc_client::query_status_or_missing().await;
    *state.tunnel_status.write().await = tunnel_status.clone();
    let gateway_status = state.gateway.status().await;
    tray::refresh_tray(&app, &config, &tunnel_status.state);
    let singbox_ready = prober::resolve_singbox_binary().is_some();
    Ok(BootstrapPayload {
        config,
        tunnel_status,
        gateway_status,
        singbox_ready,
        app_version: env!("CARGO_PKG_VERSION").to_string(),
    })
}

#[tauri::command]
pub fn parse_proxy_preview(raw: String) -> Result<ParsedProxyPreview, String> {
    let parsed = parse_proxy_input(&raw).map_err(|e| e.to_string())?;
    Ok(ParsedProxyPreview {
        name: parsed.name,
        protocol: parsed.protocol,
        host: parsed.host,
        port: parsed.port,
        username: parsed.username,
        has_secret: !parsed.secret.is_empty(),
        needs_protocol_probe: parsed.needs_protocol_probe,
        transport_params: parsed.transport_params,
    })
}

#[tauri::command]
pub async fn save_proxy_profile(
    app: AppHandle,
    state: State<'_, AppState>,
    input: SaveProfilePayload,
) -> Result<SaveProfileResponse, String> {
    let (mut protocol, host, port, username, mut secret, transport_params, default_name, needs_probe) =
        if let Some(raw) = input.raw_input.as_deref().filter(|s| !s.trim().is_empty()) {
            let parsed = parse_proxy_input(raw).map_err(|e| e.to_string())?;
            (
                input.protocol.unwrap_or(parsed.protocol),
                input.host.filter(|s| !s.trim().is_empty()).unwrap_or(parsed.host),
                input.port.unwrap_or(parsed.port),
                input.username.or(parsed.username),
                parsed.secret,
                input.transport_params.or(parsed.transport_params),
                parsed.name,
                input.auto_probe_protocol.unwrap_or(parsed.needs_protocol_probe),
            )
        } else {
            let proto = input
                .protocol
                .ok_or_else(|| "Выберите протокол прокси".to_string())?;
            let host = input
                .host
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "Укажите адрес сервера (хост)".to_string())?;
            let port = input
                .port
                .filter(|&p| p > 0)
                .ok_or_else(|| "Укажите корректный порт (1–65535)".to_string())?;
            let default_name = format!("{} ({})", proto.display_badge(), host);
            (
                proto,
                host,
                port,
                input.username.filter(|s| !s.trim().is_empty()),
                ProfileSecret::default(),
                input.transport_params,
                default_name,
                false,
            )
        };

    if let Some(val) = input.password_or_uuid.filter(|s| !s.is_empty()) {
        if protocol == ProxyProtocol::Vless {
            secret.uuid = Some(val);
        } else {
            secret.password = Some(val);
        }
    }

    if needs_probe {
        protocol = prober::detect_bare_protocol(
            &host,
            port,
            username.as_deref(),
            secret.password.as_deref(),
        )
        .await;
    }

    let profile_id = input
        .id
        .clone()
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());

    let is_edit = input.id.is_some();
    let has_secret = if is_edit && secret.is_empty() {
        keyring_store::get_secret(&profile_id)?.is_some()
    } else {
        keyring_store::save_secret(&profile_id, &secret)?;
        !secret.is_empty()
    };

    let final_name = input
        .name
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or(default_name);

    let udp_supported = protocol.supports_udp_by_default();

    let updated = {
        let mut cfg = state.config.write().await;
        if let Some(existing) = cfg.profiles.iter_mut().find(|p| p.id == profile_id) {
            existing.name = final_name;
            existing.protocol = protocol;
            existing.host = host;
            existing.port = port;
            existing.username = username;
            existing.has_secret = has_secret;
            existing.udp_supported = udp_supported;
            existing.transport_params = transport_params;
            existing.last_check = None;
        } else {
            cfg.profiles.push(ProxyProfile {
                id: profile_id.clone(),
                name: final_name,
                protocol,
                host,
                port,
                username,
                has_secret,
                udp_supported,
                transport_params,
                last_check: None,
            });
            if cfg.active_profile_id.is_none() {
                cfg.active_profile_id = Some(profile_id.clone());
            }
        }
        config_store::save_config(&cfg)?;
        cfg.clone()
    };

    if is_edit {
        let _ = tunnel::reload_if_active(&state).await;
        reload_gateway_for_config(&state, &updated).await;
    }
    let st = state.tunnel_status.read().await.state.clone();
    tray::refresh_tray(&app, &updated, &st);

    Ok(SaveProfileResponse {
        config: updated,
        saved_profile_id: profile_id,
    })
}

#[tauri::command]
pub async fn delete_proxy_profile(
    app: AppHandle,
    state: State<'_, AppState>,
    profile_id: String,
) -> Result<AppConfig, String> {
    keyring_store::delete_secret(&profile_id)?;
    let updated = {
        let mut cfg = state.config.write().await;
        cfg.profiles.retain(|p| p.id != profile_id);
        if cfg.active_profile_id.as_deref() == Some(&profile_id) {
            cfg.active_profile_id = cfg.profiles.first().map(|p| p.id.clone());
        }
        config_store::save_config(&cfg)?;
        cfg.clone()
    };
    let _ = tunnel::reload_if_active(&state).await;
    reload_gateway_for_config(&state, &updated).await;
    let st = state.tunnel_status.read().await.state.clone();
    tray::refresh_tray(&app, &updated, &st);
    Ok(updated)
}

#[tauri::command]
pub async fn set_active_profile(
    app: AppHandle,
    state: State<'_, AppState>,
    profile_id: String,
) -> Result<AppConfig, String> {
    let updated = {
        let mut cfg = state.config.write().await;
        if !cfg.profiles.iter().any(|p| p.id == profile_id) {
            return Err("Профиль не найден".to_string());
        }
        cfg.active_profile_id = Some(profile_id);
        config_store::save_config(&cfg)?;
        cfg.clone()
    };
    let _ = tunnel::reload_if_active(&state).await;
    reload_gateway_for_config(&state, &updated).await;
    let st = state.tunnel_status.read().await.state.clone();
    tray::refresh_tray(&app, &updated, &st);
    Ok(updated)
}

pub async fn reload_gateway_for_config(state: &AppState, cfg: &AppConfig) {
    if let Some(active_id) = cfg.active_profile_id.as_deref() {
        if let Some(profile) = cfg.profiles.iter().find(|p| p.id == active_id) {
            let secret = keyring_store::get_secret(active_id)
                .ok()
                .flatten()
                .unwrap_or_default();
            let _ = state.gateway.reload_if_running(profile, &secret).await;
            return;
        }
    }
    let _ = state.gateway.stop().await;
}

#[tauri::command]
pub async fn check_proxy_profile(
    state: State<'_, AppState>,
    profile_id: String,
) -> Result<ProxyCheckResult, String> {
    let profile = {
        let cfg = state.config.read().await;
        cfg.profiles
            .iter()
            .find(|p| p.id == profile_id)
            .cloned()
            .ok_or_else(|| "Профиль не найден".to_string())?
    };

    let secret = keyring_store::get_secret(&profile_id)?.unwrap_or_default();
    let result = prober::check_proxy(&profile, &secret).await;

    let mut cfg = state.config.write().await;
    if let Some(p) = cfg.profiles.iter_mut().find(|p| p.id == profile_id) {
        p.udp_supported = result.udp_supported;
        p.last_check = Some(result.to_summary());
    }
    let _ = config_store::save_config(&cfg);

    Ok(result)
}

#[tauri::command]
pub async fn update_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    settings: AppSettings,
) -> Result<AppConfig, String> {
    let (updated, kill_switch_changed, autostart_changed, new_autostart) = {
        let mut cfg = state.config.write().await;
        let ks_changed = cfg.settings.kill_switch != settings.kill_switch;
        let auto_changed = cfg.settings.autostart != settings.autostart;
        let auto_val = settings.autostart;
        cfg.settings = settings;
        config_store::save_config(&cfg)?;
        (cfg.clone(), ks_changed, auto_changed, auto_val)
    };

    if autostart_changed {
        let autolaunch = app.autolaunch();
        let res = if new_autostart {
            autolaunch.enable()
        } else {
            autolaunch.disable()
        };
        if let Err(e) = res {
            return Err(format!("Не удалось изменить настройку автозапуска ОС: {e}"));
        }
    }

    if kill_switch_changed {
        let _ = tunnel::reload_if_active(&state).await;
    }
    Ok(updated)
}
