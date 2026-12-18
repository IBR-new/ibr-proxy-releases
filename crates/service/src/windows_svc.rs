#[cfg(windows)]
pub mod platform {
    use std::ffi::OsString;
    use std::time::Duration;
    use tokio::sync::watch;
    use windows_service::service::{
        ServiceAccess, ServiceControl, ServiceControlAccept, ServiceErrorControl, ServiceExitCode,
        ServiceInfo, ServiceStartType, ServiceState, ServiceStatus, ServiceType,
    };
    use windows_service::service_control_handler::{self, ServiceControlHandlerResult};
    use windows_service::service_manager::{ServiceManager, ServiceManagerAccess};
    use windows_service::{define_windows_service, service_dispatcher};

    use crate::ipc_server::{run_ipc_server, DEFAULT_WINDOWS_PIPE};
    use crate::runner::TunnelController;
    use crate::watchdog::run_watchdog_loop;

    pub const SERVICE_NAME: &str = "IBRProxyService";
    pub const SERVICE_DISPLAY_NAME: &str = "IBR Proxy Background Service";
    pub const SERVICE_DESCRIPTION: &str =
        "Фоновая сетевая служба IBR Proxy для точечной маршрутизации выбранных программ через TUN.";

    define_windows_service!(ffi_service_main, service_main_entry);

    pub fn dispatch_service() -> Result<(), String> {
        service_dispatcher::start(SERVICE_NAME, ffi_service_main)
            .map_err(|e| format!("Ошибка запуска Windows Service Dispatcher: {e}"))
    }

    fn service_main_entry(_arguments: Vec<OsString>) {
        let _ = run_service_body();
    }

    fn run_service_body() -> Result<(), String> {
        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        let tx_handler = shutdown_tx.clone();

        let status_handle = service_control_handler::register(
            SERVICE_NAME,
            move |control_event| match control_event {
                ServiceControl::Stop | ServiceControl::Shutdown => {
                    let _ = tx_handler.send(true);
                    ServiceControlHandlerResult::NoError
                }
                ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
                _ => ServiceControlHandlerResult::NotImplemented,
            },
        )
        .map_err(|e| format!("Ошибка регистрации SCM handler: {e}"))?;

        let _ = status_handle.set_service_status(ServiceStatus {
            service_type: ServiceType::OWN_PROCESS,
            current_state: ServiceState::Running,
            controls_accepted: ServiceControlAccept::STOP | ServiceControlAccept::SHUTDOWN,
            exit_code: ServiceExitCode::Win32(0),
            checkpoint: 0,
            wait_hint: Duration::default(),
            process_id: None,
        });

        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .map_err(|e| format!("Ошибка запуска Tokio runtime: {e}"))?;

        rt.block_on(async {
            let ctrl = TunnelController::new(false);
            ctrl.cleanup_orphans().await;

            let wd_ctrl = ctrl.clone();
            let wd_rx = shutdown_rx.clone();
            let wd_task = tokio::spawn(async move {
                run_watchdog_loop(wd_ctrl, wd_rx).await;
            });

            let _ = run_ipc_server(DEFAULT_WINDOWS_PIPE, ctrl.clone(), shutdown_rx).await;
            let _ = ctrl.stop_tunnel().await;
            let _ = wd_task.await;
        });

        let _ = status_handle.set_service_status(ServiceStatus {
            service_type: ServiceType::OWN_PROCESS,
            current_state: ServiceState::Stopped,
            controls_accepted: ServiceControlAccept::empty(),
            exit_code: ServiceExitCode::Win32(0),
            checkpoint: 0,
            wait_hint: Duration::default(),
            process_id: None,
        });

        Ok(())
    }

    pub fn install_and_start_service() -> Result<(), String> {
        let exe_path = std::env::current_exe()
            .map_err(|e| format!("Не удалось определить путь к ibr-proxy-service.exe: {e}"))?;

        let manager = ServiceManager::local_computer(
            None::<&str>,
            ServiceManagerAccess::CONNECT | ServiceManagerAccess::CREATE_SERVICE,
        )
        .map_err(|e| format!("Нужны права администратора для установки службы: {e}"))?;

        let service_info = ServiceInfo {
            name: OsString::from(SERVICE_NAME),
            display_name: OsString::from(SERVICE_DISPLAY_NAME),
            service_type: ServiceType::OWN_PROCESS,
            start_type: ServiceStartType::AutoStart,
            error_control: ServiceErrorControl::Normal,
            executable_path: exe_path,
            launch_arguments: vec![OsString::from("--service")],
            dependencies: vec![],
            account_name: None, // LocalSystem (NT AUTHORITY\SYSTEM)
            account_password: None,
        };

        let service = match manager.open_service(
            SERVICE_NAME,
            ServiceAccess::START | ServiceAccess::CHANGE_CONFIG | ServiceAccess::QUERY_STATUS,
        ) {
            Ok(existing) => {
                let _ = existing.change_config(&service_info);
                existing
            }
            Err(_) => manager
                .create_service(
                    &service_info,
                    ServiceAccess::START | ServiceAccess::CHANGE_CONFIG | ServiceAccess::QUERY_STATUS,
                )
                .map_err(|e| format!("Не удалось создать службу Windows: {e}"))?,
        };

        let _ = service.set_description(SERVICE_DESCRIPTION);

        if let Ok(st) = service.query_status() {
            if st.current_state != ServiceState::Running {
                service
                    .start(&[] as &[&str])
                    .map_err(|e| format!("Служба создана, но не удалось её запустить: {e}"))?;
            }
        }
        Ok(())
    }

    pub fn uninstall_service() -> Result<(), String> {
        let manager = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT)
            .map_err(|e| format!("Нужны права администратора для удаления службы: {e}"))?;

        let Ok(service) = manager.open_service(
            SERVICE_NAME,
            ServiceAccess::STOP | ServiceAccess::DELETE | ServiceAccess::QUERY_STATUS,
        ) else {
            return Ok(());
        };

        let _ = service.stop();
        std::thread::sleep(Duration::from_millis(600));
        service
            .delete()
            .map_err(|e| format!("Не удалось удалить службу Windows: {e}"))?;
        Ok(())
    }
}
