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
    let routes = state.app_routes.lock().await;
    let current = ipc_client::query_status_or_missing().await;
    if !matches!(current.state, TunnelState::Active | TunnelState::Degraded) {
        return Ok(());
    }

    let cfg = state.config.read().await.clone();
    let mut payload = match build_start_payload(&cfg).await {
        Ok(p) => p,
        // A temporarily missing app must not tear down the other active rules.
        Err(e) if current.active_apps_count > 0 && cfg.active_profile_id.is_some() => {
            return Err(e)
        }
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

    if current.active_apps_count > 0 {
        apply_routes(&mut payload, &routes)?;
    }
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
    let _guard = state.app_routes.lock().await;
    let cfg = state.config.read().await.clone();
    let payload = build_start_payload(&cfg).await?;

    // Seamlessly install background service once on first system-proxy toggle if missing
    let current = ipc_client::query_status_or_missing().await;
    if current.state == TunnelState::ServiceMissing
        || (matches!(
            current.state,
            TunnelState::Disconnected | TunnelState::Error
        ) && matches!(ipc_client::send_request(ServiceRequest::Ping).await?,
             ServiceResponse::Pong { version } if version != env!("CARGO_PKG_VERSION")))
    {
        let installed = ipc_client::install_service_elevated().await?;
        *state.tunnel_status.write().await = installed;
    }

    let running = matches!(current.state, TunnelState::Active | TunnelState::Degraded)
        || (cfg!(target_os = "macos")
            && current.state == TunnelState::Error
            && current.probe_port.is_some());
    #[cfg(target_os = "macos")]
    super::mac_vpn::prepare(running).await?;
    match ipc_client::send_request(route_request(payload, running && cfg!(target_os = "macos")))
        .await?
    {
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
    let routes = state.app_routes.lock().await;
    let cfg = state.config.read().await.clone();
    let request = if routes.is_empty() {
        ServiceRequest::StopTunnel
    } else {
        let mut payload = build_start_payload(&cfg).await?;
        apply_routes(&mut payload, &routes)?;
        ServiceRequest::ReloadRules(payload)
    };
    match ipc_client::send_request(request).await? {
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
        format!(
            "IBR Proxy v{} ({})",
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS
        ),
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

#[cfg(target_os = "macos")]
pub fn mac_rule(item: &crate::vibe_apps::VibeAppItem) -> Result<Option<String>, String> {
    use crate::vibe_apps::LaunchKind;
    use std::io::Read;
    // A bundle-wide browser rule would also redirect unrelated personal windows.
    if matches!(
        item.launch_kind,
        LaunchKind::AiTerminal | LaunchKind::IsolatedBrowser
    ) {
        return Ok(None);
    }
    let path = std::fs::canonicalize(item.target_path.as_deref().ok_or("Нет пути к программе")?)
        .map_err(|e| format!("{} — {e}", item.name))?;
    let raw = path.to_str().ok_or("Недопустимый путь к программе")?;
    match item.launch_kind {
        LaunchKind::CliAgent => {
            let mut magic = [0; 4];
            std::fs::File::open(&path)
                .and_then(|mut f| f.read_exact(&mut magic))
                .map_err(|e| e.to_string())?;
            if !matches!(
                u32::from_be_bytes(magic),
                0xcffaedfe | 0xfeedfacf | 0xcafebabe | 0xcafebabf
            ) || matches!(
                path.file_name().and_then(|s| s.to_str()),
                Some("node" | "python" | "python3" | "bash" | "zsh" | "bun")
            ) {
                return Ok(None);
            }
            Ok(Some(format!("^{}$", regex::escape(raw))))
        }
        _ if raw.ends_with(".app") && path.join("Contents/MacOS").is_dir() => {
            Ok(Some(mac_bundle_rule(raw)))
        }
        _ => Err(format!("Не найден пакет приложения {}", item.name)),
    }
}

#[cfg(target_os = "macos")]
fn mac_bundle_rule(path: &str) -> String {
    format!("^{}/Contents/", regex::escape(path))
}

#[cfg(all(test, target_os = "macos"))]
#[test]
fn selective_rules_are_scoped_to_bundle() {
    let rule = regex::Regex::new(&mac_bundle_rule("/Applications/A+B.app")).unwrap();
    assert!(
        rule.is_match("/Applications/A+B.app/Contents/Frameworks/Helper.app/Contents/MacOS/Helper")
    );
    assert!(!rule.is_match("/Applications/A+B.app.backup/Contents/MacOS/A"));
    assert!(!rule.is_match("/Applications/AB.app/Contents/MacOS/A"));
}

type AppRoutes = std::collections::BTreeSet<String>;

fn apply_routes(payload: &mut TunnelStartPayload, routes: &AppRoutes) -> Result<(), String> {
    if routes.is_empty() {
        return Err("Не удалось восстановить маршруты программ. Остановите шлюз и запустите программы заново.".into());
    }
    payload.system_wide = false;
    payload.kill_switch = true;
    payload.extra_path_regexes = routes.iter().cloned().collect();
    Ok(())
}

// The caller holds app_routes across service changes and app launch.
pub async fn set_routes(state: &AppState, routes: &AppRoutes) -> Result<(), String> {
    let current = ipc_client::query_status_or_missing().await;
    let request = if routes.is_empty() {
        ServiceRequest::StopTunnel
    } else {
        let cfg = state.config.read().await.clone();
        let mut payload = build_start_payload(&cfg).await?;
        apply_routes(&mut payload, routes)?;
        let running = matches!(current.state, TunnelState::Active | TunnelState::Degraded)
            || (cfg!(target_os = "macos")
                && current.state == TunnelState::Error
                && current.probe_port.is_some());
        if !running
            && (current.state == TunnelState::ServiceMissing
                || matches!(ipc_client::send_request(ServiceRequest::Ping).await?,
                ServiceResponse::Pong { version } if version != env!("CARGO_PKG_VERSION")))
        {
            ipc_client::install_service_elevated().await?;
        }
        #[cfg(target_os = "macos")]
        super::mac_vpn::prepare(running).await?;
        route_request(payload, running)
    };
    match ipc_client::send_request(request).await? {
        ServiceResponse::Status(status) => {
            let ok = if routes.is_empty() {
                status.state == TunnelState::Disconnected
            } else {
                status.state == TunnelState::Active && status.active_apps_count == routes.len()
            };
            *state.tunnel_status.write().await = status;
            if !ok {
                return Err("Фоновая служба не подтвердила маршруты программ.".into());
            }
            Ok(())
        }
        ServiceResponse::Error { message, .. } => Err(message),
        _ => Err("Неожиданный ответ службы".into()),
    }
}

fn route_request(payload: TunnelStartPayload, running: bool) -> ServiceRequest {
    if running {
        ServiceRequest::ReloadRules(payload)
    } else {
        ServiceRequest::StartTunnel(payload)
    }
}

#[cfg(all(test, target_os = "macos"))]
#[test]
fn launch_adds_routes_without_switching_the_whole_mac() {
    let mut payload = TunnelStartPayload {
        profile: serde_json::from_value(serde_json::json!({
            "id":"test", "name":"Test", "protocol":"http", "host":"127.0.0.1", "port":8080
        }))
        .unwrap(),
        secret: Default::default(),
        system_wide: true,
        selected_apps: vec![],
        extra_process_names: vec![],
        extra_path_regexes: vec![],
        kill_switch: false,
    };
    let mut routes = AppRoutes::new();
    for (index, name) in ["ChatGPT", "Zed", "ChatGPT"].iter().enumerate() {
        routes.insert(mac_bundle_rule(&format!("/Applications/{name}.app")));
        apply_routes(&mut payload, &routes).unwrap();
        assert!(!payload.system_wide && payload.kill_switch);
        assert_eq!(payload.extra_path_regexes.len(), (index + 1).min(2));
        assert!(payload
            .extra_path_regexes
            .contains(&mac_bundle_rule("/Applications/ChatGPT.app")));
        let request = route_request(payload.clone(), index != 0);
        assert_eq!(
            matches!(request, ServiceRequest::StartTunnel(_)),
            index == 0
        );
    }
    routes.clear();
    assert!(apply_routes(&mut payload, &routes).is_err());
}
