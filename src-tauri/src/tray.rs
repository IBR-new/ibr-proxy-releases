use ibr_proxy_shared::ipc::ServiceRequest;
use ibr_proxy_shared::models::{AppConfig, TunnelState};
use tauri::image::Image;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Runtime};

use crate::commands::profiles::{reload_gateway_for_config, AppState};
use crate::commands::tunnel;
use crate::{config_store, ipc_client};

pub const TRAY_ID: &str = "ibr-proxy-tray";

/// Renders a crisp 32x32 RGBA tray icon with a state-colored status indicator dot.
pub fn build_tray_icon(state: &TunnelState) -> Image<'static> {
    let size = 32usize;
    let mut rgba = vec![0u8; size * size * 4];
    let cx = (size as f32 - 1.0) / 2.0;
    let cy = (size as f32 - 1.0) / 2.0;

    let badge_rgb: (u8, u8, u8) = match state {
        TunnelState::Active => (34, 197, 94),       // semantic green ✓
        TunnelState::Degraded => (232, 15, 82),     // IBR crimson alert
        TunnelState::Error => (232, 15, 82),        // IBR crimson
        TunnelState::Connecting => (242, 241, 238), // warm white
        _ => (128, 132, 125),                       // brandbook muted halftone
    };

    for y in 0..size {
        for x in 0..size {
            let idx = (y * size + x) * 4;
            let dx = (x as f32 - cx) / (size as f32 / 2.0);
            let dy = (y as f32 - cy) / (size as f32 / 2.0);
            let super_r = (dx.abs().powi(4) + dy.abs().powi(4)).powf(0.25);

            // Base Dark Glass charcoal squircle (#15181F) with IBR crimson (#E80F52) core ring
            if super_r <= 0.90 {
                let mut r = 21u8;
                let mut g = 24u8;
                let mut b = 31u8;

                // Subtle glass edge highlight
                if super_r >= 0.80 {
                    r = 46;
                    g = 50;
                    b = 62;
                }

                // IBR crimson node ring & warm-white center dot
                let dist = ((x as f32 - cx).powi(2) + (y as f32 - cy).powi(2)).sqrt();
                if (dist - 8.2).abs() <= 1.8 {
                    r = 232;
                    g = 15;
                    b = 82;
                } else if dist <= 3.0 {
                    r = 242;
                    g = 241;
                    b = 238;
                }
                rgba[idx] = r;
                rgba[idx + 1] = g;
                rgba[idx + 2] = b;
                rgba[idx + 3] = 255;
            }

            // Bottom-right status dot with dark halo ring
            let bdx = x as f32 - 24.5;
            let bdy = y as f32 - 24.5;
            let bd = (bdx * bdx + bdy * bdy).sqrt();
            if bd <= 5.5 {
                if bd <= 4.1 {
                    rgba[idx] = badge_rgb.0;
                    rgba[idx + 1] = badge_rgb.1;
                    rgba[idx + 2] = badge_rgb.2;
                    rgba[idx + 3] = 255;
                } else {
                    rgba[idx] = 10;
                    rgba[idx + 1] = 11;
                    rgba[idx + 2] = 15;
                    rgba[idx + 3] = 255;
                }
            }
        }
    }

    Image::new_owned(rgba, size as u32, size as u32)
}

fn status_menu_label(state: &TunnelState) -> &'static str {
    match state {
        TunnelState::Active => "Статус: Работает (прокси активен)",
        TunnelState::Connecting => "Статус: Подключение...",
        TunnelState::Degraded => "Статус: Kill-Switch (прокси недоступен)",
        TunnelState::Stopping => "Статус: Остановка...",
        TunnelState::Error => "Статус: Ошибка подключения",
        TunnelState::ServiceMissing => "Статус: Служба не настроена",
        TunnelState::Disconnected => "Статус: Отключено",
    }
}

pub fn build_tray_menu<R: Runtime>(
    app: &AppHandle<R>,
    cfg: &AppConfig,
    state: &TunnelState,
) -> tauri::Result<Menu<R>> {
    let menu = Menu::new(app)?;

    let status_item = MenuItem::with_id(app, "tray_status", status_menu_label(state), false, None::<&str>)?;
    menu.append(&status_item)?;

    let is_running = matches!(state, TunnelState::Active | TunnelState::Degraded);
    let toggle_label = if is_running {
        "Выключить системный прокси"
    } else {
        "Включить системный прокси"
    };
    let can_toggle = *state != TunnelState::ServiceMissing && cfg.active_profile_id.is_some();
    let toggle_item = MenuItem::with_id(app, "tray_toggle", toggle_label, can_toggle, None::<&str>)?;
    menu.append(&toggle_item)?;

    if !cfg.profiles.is_empty() {
        menu.append(&PredefinedMenuItem::separator(app)?)?;
        for profile in &cfg.profiles {
            let checked = cfg.active_profile_id.as_deref() == Some(profile.id.as_str());
            let label = format!("{} [{}]", profile.name, profile.protocol.display_badge());
            let item = CheckMenuItem::with_id(
                app,
                format!("tray_profile:{}", profile.id),
                label,
                true,
                checked,
                None::<&str>,
            )?;
            menu.append(&item)?;
        }
    }

    menu.append(&PredefinedMenuItem::separator(app)?)?;
    menu.append(&MenuItem::with_id(
        app,
        "tray_show",
        "Открыть окно IBR Proxy",
        true,
        None::<&str>,
    )?)?;
    menu.append(&MenuItem::with_id(
        app,
        "tray_quit",
        "Выйти полностью",
        true,
        None::<&str>,
    )?)?;

    Ok(menu)
}

pub fn show_main_window<R: Runtime>(app: &AppHandle<R>) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

pub fn refresh_tray<R: Runtime>(app: &AppHandle<R>, cfg: &AppConfig, state: &TunnelState) {
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        let _ = tray.set_icon(Some(build_tray_icon(state)));
        let _ = tray.set_tooltip(Some(format!("IBR Proxy — {}", status_menu_label(state))));
        if let Ok(menu) = build_tray_menu(app, cfg, state) {
            let _ = tray.set_menu(Some(menu));
        }
    }
}

pub fn setup_tray(app: &AppHandle) -> tauri::Result<()> {
    let state_ref = app.state::<AppState>();
    let cfg = state_ref.config.blocking_read().clone();
    let st = state_ref.tunnel_status.blocking_read().state.clone();
    let menu = build_tray_menu(app, &cfg, &st)?;

    TrayIconBuilder::with_id(TRAY_ID)
        .icon(build_tray_icon(&st))
        .tooltip("IBR Proxy")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main_window(tray.app_handle());
            }
        })
        .on_menu_event(|app, event| {
            let id = event.id().as_ref().to_string();
            if id == "tray_show" {
                show_main_window(app);
                return;
            }
            if id == "tray_quit" {
                let handle = app.clone();
                tauri::async_runtime::spawn(async move {
                    let state = handle.state::<AppState>();
                    let _ = state.gateway.stop().await;
                    let _ = ipc_client::send_request(ServiceRequest::StopTunnel).await;
                    handle.exit(0);
                });
                return;
            }
            if id == "tray_toggle" {
                let handle = app.clone();
                tauri::async_runtime::spawn(async move {
                    let state = handle.state::<AppState>();
                    let current = ipc_client::query_status_or_missing().await;
                    if matches!(current.state, TunnelState::Active | TunnelState::Degraded) {
                        if let Ok(ibr_proxy_shared::ipc::ServiceResponse::Status(s)) =
                            ipc_client::send_request(ServiceRequest::StopTunnel).await
                        {
                            *state.tunnel_status.write().await = s.clone();
                            let cfg = state.config.read().await.clone();
                            refresh_tray(&handle, &cfg, &s.state);
                        }
                    } else {
                        let cfg = state.config.read().await.clone();
                        if let Ok(payload) = tunnel::build_start_payload(&cfg).await {
                            if let Ok(ibr_proxy_shared::ipc::ServiceResponse::Status(s)) =
                                ipc_client::send_request(ServiceRequest::StartTunnel(payload)).await
                            {
                                *state.tunnel_status.write().await = s.clone();
                                refresh_tray(&handle, &cfg, &s.state);
                            }
                        } else {
                            show_main_window(&handle);
                        }
                    }
                });
                return;
            }
            if let Some(profile_id) = id.strip_prefix("tray_profile:") {
                let profile_id = profile_id.to_string();
                let handle = app.clone();
                tauri::async_runtime::spawn(async move {
                    let state = handle.state::<AppState>();
                    let updated_cfg = {
                        let mut cfg = state.config.write().await;
                        if cfg.profiles.iter().any(|p| p.id == profile_id) {
                            cfg.active_profile_id = Some(profile_id);
                            let _ = config_store::save_config(&cfg);
                        }
                        cfg.clone()
                    };
                    let _ = tunnel::reload_if_active(&state).await;
                    reload_gateway_for_config(&state, &updated_cfg).await;
                    let st = state.tunnel_status.read().await.state.clone();
                    refresh_tray(&handle, &updated_cfg, &st);
                });
            }
        })
        .build(app)?;

    Ok(())
}
