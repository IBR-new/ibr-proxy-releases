use ibr_proxy_shared::ipc::{ServiceRequest, ServiceResponse, TunnelStartPayload};
use ibr_proxy_shared::log_sanitizer::sanitize_log;
use ibr_proxy_shared::models::{AppConfig, TunnelState, TunnelStatusPayload};
use tauri::{AppHandle, State};

use crate::commands::profiles::AppState;
use crate::{ipc_client, keyring_store, tray};

pub async fn build_start_payload(cfg: &AppConfig) -> Result<TunnelStartPayload, String> {
    let active_id = cfg
        .active_profile_id
        .as_deref()
        .ok_or_else(|| "Сначала добавьте и выберите профиль прокси.".to_string())?;

    let profile = cfg
        .profiles
        .iter()
        .find(|p| p.id == active_id)
        .cloned()
        .ok_or_else(|| "Выбранный профиль прокси не найден.".to_string())?;

    let secret = keyring_store::get_secret(active_id)?.unwrap_or_default();

    Ok(TunnelStartPayload {
        profile,
        secret,
        system_wide: true,
        selected_apps: Vec::new(),
        extra_process_names: Vec::new(),
        extra_path_regexes: Vec::new(),
        kill_switch: cfg.settings.kill_switch,
    })
}

/// Hot-reloads sing-box rules on the fly if the tunnel is currently Active/Degraded.
pub async fn reload_if_active(state: &State<'_, AppState>) -> Result<(), String> {
    let current = ipc_client::query_status_or_missing().await;
    if !matches!(current.state, TunnelState::Active | TunnelState::Degraded) {
        return Ok(());
    }

    let cfg = state.config.read().await.clone();
    let payload = match build_start_payload(&cfg).await {
        Ok(p) => p,
        Err(_) => {
            // If user unchecked the very last app/preset while active, cleanly stop the tunnel
            if let Ok(ServiceResponse::Status(s)) =
                ipc_client::send_request(ServiceRequest::StopTunnel).await
            {
                *state.tunnel_status.write().await = s;
            }
            return Ok(());
        }
    };

    match ipc_client::send_request(ServiceRequest::ReloadRules(payload)).await? {
        ServiceResponse::Status(s) => {
            *state.tunnel_status.write().await = s;
            Ok(())
        }
        ServiceResponse::Error { message, .. } => Err(message),
        _ => Ok(()),
    }
}

#[tauri::command]
pub async fn poll_tunnel_status(state: State<'_, AppState>) -> Result<TunnelStatusPayload, String> {
    let status = ipc_client::query_status_or_missing().await;
    *state.tunnel_status.write().await = status.clone();
    Ok(status)
}

#[tauri::command]
pub async fn install_service(state: State<'_, AppState>) -> Result<TunnelStatusPayload, String> {
    let status = ipc_client::install_service_elevated().await?;
    *state.tunnel_status.write().await = status.clone();
    Ok(status)
}

#[tauri::command]
pub async fn start_tunnel(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<TunnelStatusPayload, String> {
    let cfg = state.config.read().await.clone();
    let payload = build_start_payload(&cfg).await?;

    // Seamlessly install background service once on first system-proxy toggle if missing
    let current = ipc_client::query_status_or_missing().await;
    if current.state == TunnelState::ServiceMissing {
        let installed = ipc_client::install_service_elevated().await?;
        *state.tunnel_status.write().await = installed;
    }

    match ipc_client::send_request(ServiceRequest::StartTunnel(payload)).await? {
        ServiceResponse::Status(s) => {
            *state.tunnel_status.write().await = s.clone();
            tray::refresh_tray(&app, &cfg, &s.state);
            Ok(s)
        }
        ServiceResponse::Error { message, .. } => {
            let status = ipc_client::query_status_or_missing().await;
            *state.tunnel_status.write().await = status.clone();
            tray::refresh_tray(&app, &cfg, &status.state);
            Err(message)
        }
        _ => Err("Неожиданный ответ фоновой службы".to_string()),
    }
}

#[tauri::command]
pub async fn stop_tunnel(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<TunnelStatusPayload, String> {
    let cfg = state.config.read().await.clone();
    match ipc_client::send_request(ServiceRequest::StopTunnel).await? {
        ServiceResponse::Status(s) => {
            *state.tunnel_status.write().await = s.clone();
            tray::refresh_tray(&app, &cfg, &s.state);
            Ok(s)
        }
        ServiceResponse::Error { message, .. } => Err(message),
        _ => Err("Неожиданный ответ фоновой службы".to_string()),
    }
}

#[tauri::command]
pub async fn get_diagnostic_logs(state: State<'_, AppState>) -> Result<Vec<String>, String> {
    let cfg = state.config.read().await.clone();
    let mut secrets = Vec::new();
    for p in &cfg.profiles {
        if let Ok(Some(sec)) = keyring_store::get_secret(&p.id) {
            secrets.extend(sec.secret_values());
        }
    }

    let gw = state.gateway.status().await;
    let mut lines = vec![
        format!("IBR Proxy v{} ({})", env!("CARGO_PKG_VERSION"), std::env::consts::OS),
        format!(
            "Профилей: {}, системный Kill-Switch: {}, локальный шлюз: {}",
            cfg.profiles.len(),
            cfg.settings.kill_switch,
            if gw.active {
                format!("активен (127.0.0.1:{})", gw.port.unwrap_or(0))
            } else {
                "выключен".to_string()
            }
        ),
    ];

    match ipc_client::send_request(ServiceRequest::GetLogs { lines: 200 }).await {
        Ok(ServiceResponse::Logs(svc_logs)) => {
            lines.push("--- Логи службы ibr-proxy-service ---".to_string());
            for l in svc_logs {
                lines.push(sanitize_log(&l, &secrets));
            }
        }
        Err(e) => {
            lines.push(format!("--- Служба ibr-proxy-service недоступна: {e} ---"));
        }
        _ => {}
    }

    Ok(lines)
}
