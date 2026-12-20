#[cfg(target_os = "macos")]
mod guard;
pub mod commands;
pub mod config_store;
pub mod ipc_client;
pub mod keyring_store;
pub mod launcher;
pub mod presets;
pub mod prober;
pub mod scanner;
pub mod tray;
pub mod updater_check;
pub mod vibe_apps;

use commands::apps::{
    get_gateway_status, get_vibe_catalog, launch_vibe_app, pick_manual_app, scan_apps_and_presets,
    stop_local_gateway, toggle_app, toggle_preset,
};
use commands::profiles::{
    check_proxy_profile, delete_proxy_profile, get_app_bootstrap, parse_proxy_preview,
    save_proxy_profile, set_active_profile, update_settings, AppState,
};
use commands::tunnel::{
    build_start_payload, get_diagnostic_logs, install_service, poll_tunnel_status, start_tunnel,
    stop_tunnel,
};
use ibr_proxy_shared::ipc::{ServiceRequest, ServiceResponse};
use ibr_proxy_shared::models::TunnelState;
use std::time::Duration;
use tauri::{Manager, WindowEvent};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt};
use tauri_plugin_notification::NotificationExt;
use updater_check::check_for_updates;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(target_os = "macos")]
    if let Some(mode) = std::env::args().nth(1) {
        if matches!(mode.as_str(), "--guard-system" | "--guard-gateway") {
            return guard::run(&mode);
        }
    }
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            tray::show_main_window(app);
        }))
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            Some(vec!["--minimized"]),
        ))
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(AppState::load_initial())
        .setup(|app| {
            let handle = app.handle().clone();
            tray::setup_tray(&handle)?;

            let initial_cfg = {
                let st = app.state::<AppState>();
                let cfg = st.config.blocking_read().clone();
                cfg
            };

            // Sync OS autostart preference
            let autolaunch = app.autolaunch();
            if initial_cfg.settings.autostart {
                let _ = autolaunch.enable();
            }

            // Start silently minimized in tray if configured or launched via OS autostart
            let launched_minimized = std::env::args().any(|a| a == "--minimized");
            if initial_cfg.settings.start_minimized || launched_minimized {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.hide();
                }
            }

            // Optional silent auto-connect on OS boot / app launch
            if initial_cfg.settings.auto_connect {
                let connect_handle = handle.clone();
                tauri::async_runtime::spawn(async move {
                    let st = connect_handle.state::<AppState>();
                    let _guard = st.app_routes.lock().await;
                    let status = ipc_client::query_status_or_missing().await;
                    if status.state == TunnelState::Disconnected {
                        let cfg = st.config.read().await.clone();
                        if let Ok(payload) = build_start_payload(&cfg).await {
                            if let Ok(ServiceResponse::Status(next)) =
                                ipc_client::send_request(ServiceRequest::StartTunnel(payload)).await
                            {
                                *st.tunnel_status.write().await = next.clone();
                                tray::refresh_tray(&connect_handle, &cfg, &next.state);
                            }
                        }
                    }
                });
            }

            // Background status poller: keeps tray icon synced and fires native OS alerts on Kill-Switch transitions
            let monitor_handle = handle.clone();
            tauri::async_runtime::spawn(async move {
                let mut prev_state: Option<TunnelState> = None;
                loop {
                    tokio::time::sleep(Duration::from_secs(3)).await;
                    let current = ipc_client::query_status_or_missing().await;
                    let state = monitor_handle.state::<AppState>();
                    *state.tunnel_status.write().await = current.clone();

                    if prev_state.as_ref() != Some(&current.state) {
                        let cfg = state.config.read().await.clone();
                        tray::refresh_tray(&monitor_handle, &cfg, &current.state);

                        if prev_state == Some(TunnelState::Active)
                            && current.state == TunnelState::Degraded
                        {
                            let body = if cfg.settings.kill_switch || current.active_apps_count > 0 {
                                "Прокси перестал отвечать. Трафик выбранных программ заблокирован (Kill-Switch), переподключаемся..."
                            } else {
                                "Прокси перестал отвечать. Временно включён прямой режим, ожидаем восстановления..."
                            };
                            let _ = monitor_handle
                                .notification()
                                .builder()
                                .title("IBR Proxy — обрыв прокси")
                                .body(body)
                                .show();
                        } else if prev_state == Some(TunnelState::Degraded)
                            && current.state == TunnelState::Active
                        {
                            let _ = monitor_handle
                                .notification()
                                .builder()
                                .title("IBR Proxy — связь восстановлена")
                                .body("Прокси снова работает в штатном режиме.")
                                .show();
                        }

                        prev_state = Some(current.state);
                    }
                }
            });

            Ok(())
        })
        .on_window_event(|window, event| {

            if let WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == "main" {
                    api.prevent_close();
                    window.app_handle().exit(0);
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_app_bootstrap,
            parse_proxy_preview,
            save_proxy_profile,
            delete_proxy_profile,
            set_active_profile,
            check_proxy_profile,
            update_settings,
            scan_apps_and_presets,
            get_vibe_catalog,
            launch_vibe_app,
            get_gateway_status,
            stop_local_gateway,
            toggle_preset,
            toggle_app,
            pick_manual_app,
            poll_tunnel_status,
            install_service,
            start_tunnel,
            stop_tunnel,
            get_diagnostic_logs,
            check_for_updates,
            updater_check::install_update,
        ])
        .build(tauri::generate_context!())
        .expect("error while building IBR Proxy")
        .run(|app, event| {
            if matches!(event, tauri::RunEvent::Exit) {
                tauri::async_runtime::block_on(async {
                    let state = app.state::<AppState>();
                    let _lock = state.app_routes.lock().await;
                    state.gateway.stop().await;
                    let _ = ipc_client::send_request(ServiceRequest::StopTunnel).await;
                });
            }
        });
}
