use ibr_proxy_shared::models::TunnelState;
use reqwest::{Client, Proxy};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::watch;
use tokio::time::sleep;

use crate::runner::TunnelController;

const BACKOFF_SECS: &[u64] = &[2, 5, 10, 30];

pub async fn run_watchdog_loop(
    controller: Arc<TunnelController>,
    mut shutdown: watch::Receiver<bool>,
) {
    let mut consecutive_failures: u32 = 0;
    let mut backoff_idx: usize = 0;
    let mut ticks_until_probe: u32 = 15;

    loop {
        tokio::select! {
            _ = shutdown.changed() => {
                if *shutdown.borrow() {
                    break;
                }
            }
            _ = sleep(Duration::from_secs(1)) => {}
        }

        // Always supervise child process every 1s so crashes recover in <500ms
        controller.supervise_child().await;

        let Some((state, port, kill_switch)) = controller.watchdog_snapshot().await else {
            consecutive_failures = 0;
            backoff_idx = 0;
            ticks_until_probe = 15;
            continue;
        };

        if !matches!(state, TunnelState::Active | TunnelState::Degraded) {
            consecutive_failures = 0;
            backoff_idx = 0;
            ticks_until_probe = 15;
            continue;
        }

        if ticks_until_probe > 1 {
            ticks_until_probe -= 1;
            continue;
        }

        let healthy = probe_via_local_port(port).await;
        if healthy {
            if state == TunnelState::Degraded {
                controller
                    .push_log("Прокси снова доступен — восстанавливаем штатную работу туннеля.".into(), &[])
                    .await;
                if !kill_switch {
                    controller.apply_soft_bypass(false).await;
                }
                controller.set_degraded(false, None).await;
            }
            consecutive_failures = 0;
            backoff_idx = 0;
            ticks_until_probe = 15;
        } else {
            consecutive_failures = consecutive_failures.saturating_add(1);
            if consecutive_failures >= 2 {
                let msg = if kill_switch {
                    "Прокси не отвечает — трафик выбранных программ заблокирован от утечки IP (Kill-Switch). Переподключаем..."
                } else {
                    "Прокси не отвечает — временно включён прямой режим (Kill-Switch отключён). Ожидаем восстановления..."
                };
                if state != TunnelState::Degraded {
                    controller.push_log(msg.to_string(), &[]).await;
                    controller.set_degraded(true, Some(msg.to_string())).await;
                    if !kill_switch {
                        controller.apply_soft_bypass(true).await;
                    }
                } else if consecutive_failures == 4
                    || (consecutive_failures > 4 && (consecutive_failures - 4) % 6 == 0)
                {
                    // Edge Case #8: Recover frozen sockets after laptop sleep/wake or Wi-Fi network switch
                    controller.bounce_active_tunnel_for_network_recovery().await;
                }
                let delay = BACKOFF_SECS[backoff_idx.min(BACKOFF_SECS.len() - 1)];
                backoff_idx = (backoff_idx + 1).min(BACKOFF_SECS.len() - 1);
                ticks_until_probe = delay as u32;
            } else {
                // Fast confirmation retry before triggering Kill-Switch alert
                ticks_until_probe = 2;
            }
        }
    }
}

async fn probe_via_local_port(port: u16) -> bool {
    let Ok(proxy) = Proxy::all(format!("socks5h://127.0.0.1:{port}")) else {
        return false;
    };
    let Ok(client) = Client::builder()
        .proxy(proxy)
        .timeout(Duration::from_secs(5))
        .build()
    else {
        return false;
    };

    if let Ok(resp) = client.get("http://cp.cloudflare.com/generate_204").send().await {
        if resp.status().is_success() || resp.status().as_u16() == 204 {
            return true;
        }
    }
    if let Ok(resp) = client.get("https://1.1.1.1/cdn-cgi/trace").send().await {
        if resp.status().is_success() {
            return true;
        }
    }
    false
}
