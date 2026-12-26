mod ipc_server;
mod mac_dns;
mod macos_daemon;
mod network_guard;
mod runner;
mod watchdog;
mod windows_svc;

use std::sync::Arc;
use tokio::sync::watch;

use crate::ipc_server::run_ipc_server;
use crate::runner::TunnelController;
use crate::watchdog::run_watchdog_loop;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let first = args.first().map(String::as_str).unwrap_or("--console");

    match first {
        "install" => {
            #[cfg(windows)]
            {
                if let Err(e) = windows_svc::platform::install_and_start_service() {
                    eprintln!("{e}");
                    std::process::exit(1);
                }
                println!("IBRProxyService успешно установлена и запущена.");
                return;
            }
            #[cfg(target_os = "macos")]
            {
                if let Err(e) = macos_daemon::platform::install_and_start_daemon() {
                    eprintln!("{e}");
                    std::process::exit(1);
                }
                println!("LaunchDaemon su.increase.ibr-proxy.service установлен и запущен.");
                return;
            }
            #[cfg(not(any(windows, target_os = "macos")))]
            {
                eprintln!("Установка службы поддерживается на Windows и macOS.");
                std::process::exit(1);
            }
        }
        "uninstall" => {
            #[cfg(windows)]
            {
                if let Err(e) = windows_svc::platform::uninstall_service() {
                    eprintln!("{e}");
                    std::process::exit(1);
                }
                println!("IBRProxyService удалена.");
                return;
            }
            #[cfg(target_os = "macos")]
            {
                if let Err(e) = macos_daemon::platform::uninstall_daemon() {
                    eprintln!("{e}");
                    std::process::exit(1);
                }
                println!("LaunchDaemon удалён.");
                return;
            }
            #[cfg(not(any(windows, target_os = "macos")))]
            {
                return;
            }
        }
        "--service" => {
            #[cfg(windows)]
            {
                if let Err(e) = windows_svc::platform::dispatch_service() {
                    eprintln!("{e}");
                    std::process::exit(1);
                }
                return;
            }
            #[cfg(not(windows))]
            {
                run_console_mode(&args);
            }
        }
        _ => {
            run_console_mode(&args);
        }
    }
}

fn run_console_mode(args: &[String]) {
    let custom_pipe = args
        .windows(2)
        .find(|w| w[0] == "--pipe")
        .map(|w| w[1].clone());

    let endpoint = custom_pipe.unwrap_or_else(|| {
        #[cfg(windows)]
        {
            ipc_server::DEFAULT_WINDOWS_PIPE.to_string()
        }
        #[cfg(not(windows))]
        {
            ipc_server::DEFAULT_UNIX_SOCKET.to_string()
        }
    });

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("failed to start Tokio runtime");

    rt.block_on(async move {
        let ctrl: Arc<TunnelController> = TunnelController::new(true);
        ctrl.cleanup_orphans().await;

        let (tx, rx) = watch::channel(false);
        let wd_ctrl = ctrl.clone();
        let wd_rx = rx.clone();
        let wd_task = tokio::spawn(async move {
            run_watchdog_loop(wd_ctrl, wd_rx).await;
        });

        let ctrl_c_tx = tx.clone();
        tokio::spawn(async move {
            // launchd stops the service with SIGTERM
            #[cfg(unix)]
            {
                use tokio::signal::unix::{signal, SignalKind};
                if let Ok(mut term) = signal(SignalKind::terminate()) {
                    tokio::select! {
                        _ = tokio::signal::ctrl_c() => {}
                        _ = term.recv() => {}
                    }
                } else {
                    let _ = tokio::signal::ctrl_c().await;
                }
            }
            #[cfg(not(unix))]
            let _ = tokio::signal::ctrl_c().await;
            let _ = ctrl_c_tx.send(true);
        });

        if let Err(e) = run_ipc_server(&endpoint, ctrl.clone(), rx).await {
            eprintln!("IPC server error: {e}");
        }
        let _ = ctrl.stop_tunnel().await;
        let _ = wd_task.await;
    });
}
