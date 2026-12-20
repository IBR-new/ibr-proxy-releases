use ibr_proxy_shared::models::{AppConfig, AppSource, SelectedApp, TunnelState};
use serde::Serialize;
use tauri::State;

use crate::commands::profiles::AppState;
use crate::commands::tunnel;
use crate::launcher::{GatewayStatus, LaunchAppResponse};
use crate::presets::{self, VibePreset};
use crate::scanner::{self, ScannedApp};
use crate::vibe_apps::{self, VibeAppItem};
use crate::{config_store, keyring_store};

#[derive(Debug, Clone, Serialize)]
pub struct AppsAndPresetsPayload {
    pub presets: Vec<VibePreset>,
    pub apps: Vec<ScannedApp>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PickManualAppResponse {
    pub config: AppConfig,
    pub added_app: Option<ScannedApp>,
}

#[tauri::command]
pub async fn scan_apps_and_presets(
    state: State<'_, AppState>,
    force_refresh: bool,
) -> Result<AppsAndPresetsPayload, String> {
    if !force_refresh {
        let cached = state.scanned_apps_cache.read().await;
        if !cached.is_empty() {
            return Ok(AppsAndPresetsPayload {
                presets: presets::detect_presets(),
                apps: cached.clone(),
            });
        }
    }

    let (apps, preset_list) = tokio::task::spawn_blocking(|| {
        let apps = scanner::scan_installed_apps();
        let preset_list = presets::detect_presets();
        (apps, preset_list)
    })
    .await
    .map_err(|e| format!("Ошибка сканирования приложений: {e}"))?;

    *state.scanned_apps_cache.write().await = apps.clone();

    Ok(AppsAndPresetsPayload {
        presets: preset_list,
        apps,
    })
}

#[tauri::command]
pub async fn toggle_preset(
    state: State<'_, AppState>,
    preset_id: String,
    enabled: bool,
) -> Result<AppConfig, String> {
    let updated = {
        let mut cfg = state.config.write().await;
        if enabled {
            if !cfg.routing.enabled_presets.iter().any(|id| id == &preset_id) {
                cfg.routing.enabled_presets.push(preset_id);
            }
        } else {
            cfg.routing.enabled_presets.retain(|id| id != &preset_id);
        }
        config_store::save_config(&cfg)?;
        cfg.clone()
    };

    let _ = tunnel::reload_if_active(&state).await;
    Ok(updated)
}

#[tauri::command]
pub async fn toggle_app(
    state: State<'_, AppState>,
    app: SelectedApp,
    enabled: bool,
) -> Result<AppConfig, String> {
    let updated = {
        let mut cfg = state.config.write().await;
        if enabled {
            if !cfg
                .routing
                .selected_apps
                .iter()
                .any(|existing| existing.id == app.id)
            {
                cfg.routing.selected_apps.push(app);
            }
        } else {
            cfg.routing.selected_apps.retain(|existing| existing.id != app.id);
        }
        config_store::save_config(&cfg)?;
        cfg.clone()
    };

    let _ = tunnel::reload_if_active(&state).await;
    Ok(updated)
}

#[tauri::command]
pub async fn pick_manual_app(state: State<'_, AppState>) -> Result<PickManualAppResponse, String> {
    let picked = {
        let mut dialog = rfd::AsyncFileDialog::new().set_title("Выберите программу для прокси");
        #[cfg(windows)]
        {
            dialog = dialog.add_filter("Программы Windows (*.exe)", &["exe"]);
        }
        #[cfg(target_os = "macos")]
        {
            dialog = dialog.add_filter("Приложения macOS (*.app)", &["app"]);
        }
        dialog.pick_file().await
    };

    let Some(file_handle) = picked else {
        let cfg = state.config.read().await.clone();
        return Ok(PickManualAppResponse {
            config: cfg,
            added_app: None,
        });
    };

    let path = file_handle.path().to_path_buf();
    let display_name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Приложение")
        .to_string();
    let exe_str = path.to_string_lossy().into_owned();
    let selected = scanner::build_selected_app(&display_name, &exe_str, AppSource::Manual);

    #[cfg(windows)]
    let icon_data_url = {
        use base64::engine::general_purpose::STANDARD;
        use base64::Engine;
        scanner::windows::extract_exe_icon_png(&path)
            .map(|bytes| format!("data:image/png;base64,{}", STANDARD.encode(bytes)))
    };
    #[cfg(not(windows))]
    let icon_data_url: Option<String> = None;

    let scanned = ScannedApp {
        id: selected.id.clone(),
        display_name: selected.display_name.clone(),
        exe_path: selected.exe_path.clone(),
        process_name: selected.process_name.clone(),
        install_dir_regex: selected.install_dir_regex.clone(),
        match_mode: selected.match_mode.clone(),
        icon_data_url,
    };

    let updated = {
        let mut cfg = state.config.write().await;
        if !cfg
            .routing
            .selected_apps
            .iter()
            .any(|a| a.id == selected.id)
        {
            cfg.routing.selected_apps.push(selected);
        }
        config_store::save_config(&cfg)?;
        cfg.clone()
    };

    let _ = tunnel::reload_if_active(&state).await;

    Ok(PickManualAppResponse {
        config: updated,
        added_app: Some(scanned),
    })
}

#[tauri::command]
pub async fn get_vibe_catalog(
    state: State<'_, AppState>,
    force_refresh: bool,
) -> Result<Vec<VibeAppItem>, String> {
    let scanned = {
        let cached = state.scanned_apps_cache.read().await;
        if !force_refresh && !cached.is_empty() {
            Some(cached.clone())
        } else {
            None
        }
    };

    let apps = match scanned {
        Some(list) => list,
        None => {
            let fresh = tokio::task::spawn_blocking(scanner::scan_installed_apps)
                .await
                .map_err(|e| format!("Ошибка сканирования установленных программ: {e}"))?;
            *state.scanned_apps_cache.write().await = fresh.clone();
            fresh
        }
    };

    tokio::task::spawn_blocking(move || vibe_apps::detect_vibe_apps(&apps))
        .await
        .map_err(|e| format!("Ошибка построения каталога программ: {e}"))
}

#[tauri::command]
pub async fn launch_vibe_app(
    state: State<'_, AppState>,
    app_id: String,
    force_restart: bool,
) -> Result<LaunchAppResponse, String> {
    let (profile, secret) = {
        let cfg = state.config.read().await;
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
        (profile, secret)
    };

    let cached_apps = state.scanned_apps_cache.read().await.clone();
    let apps = if cached_apps.is_empty() {
        let fresh = tokio::task::spawn_blocking(scanner::scan_installed_apps)
            .await
            .map_err(|e| format!("Ошибка сканирования приложений: {e}"))?;
        *state.scanned_apps_cache.write().await = fresh.clone();
        fresh
    } else {
        cached_apps
    };

    let catalog = tokio::task::spawn_blocking(move || vibe_apps::detect_vibe_apps(&apps))
        .await
        .map_err(|e| format!("Ошибка каталога программ: {e}"))?;

    let item = catalog
        .into_iter()
        .find(|a| a.id == app_id)
        .ok_or_else(|| "Программа не найдена в каталоге.".to_string())?;

    let mut routes = state.app_routes.lock().await;
    let current = crate::ipc_client::query_status_or_missing().await;
    let global = current.active_apps_count == 0 && matches!(current.state, TunnelState::Active | TunnelState::Degraded);
    if let Some(confirm) = state.gateway.check_restart(&item, global, force_restart).await? {
        return Ok(confirm);
    }
    #[cfg(target_os = "macos")]
    let rule = tunnel::mac_rule(&item)?;
    #[cfg(not(target_os = "macos"))]
    let rule: Option<String> = None;

    let mut pending = routes.clone();
    if let Some(rule) = rule.as_ref() {
        pending.insert(rule.clone());
    }
    let changed = rule.is_some() && !global &&
        (pending != *routes || current.state != TunnelState::Active || current.active_apps_count != pending.len());
    if changed {
        state.gateway.ensure_running(&profile, &secret).await?;
        tunnel::set_routes(&state, &pending).await?;
    }
    match state.gateway.launch_app_item(&item, &profile, &secret).await {
        Ok(mut response) => {
            *routes = pending;
            if rule.is_some() && !global {
                if let LaunchAppResponse::Launched { message, .. } = &mut response {
                    *message = format!("{} запущен через прокси ({})", item.name, profile.name);
                }
            }
            Ok(response)
        }
        Err(e) => {
            if changed {
                tunnel::set_routes(&state, &routes).await?;
            }
            Err(e)
        }
    }
}

#[tauri::command]
pub async fn get_gateway_status(state: State<'_, AppState>) -> Result<GatewayStatus, String> {
    Ok(state.gateway.status().await)
}

#[tauri::command]
pub async fn stop_local_gateway(state: State<'_, AppState>) -> Result<GatewayStatus, String> {
    let mut routes = state.app_routes.lock().await;
    if crate::ipc_client::query_status_or_missing().await.active_apps_count > 0 {
        tunnel::set_routes(&state, &Default::default()).await?;
    }
    routes.clear();
    Ok(state.gateway.stop().await)
}
