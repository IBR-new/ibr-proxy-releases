use ibr_proxy_shared::ipc::{ServiceRequest, ServiceResponse};
use ibr_proxy_shared::models::{TunnelState, TunnelStatusPayload};
use std::path::PathBuf;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::time::{sleep, timeout};

#[cfg(windows)]
const PIPE_NAME: &str = r"\\.\pipe\ibr-proxy-service";
#[cfg(unix)]
const SOCKET_PATH: &str = "/var/run/ibr-proxy.sock";

pub async fn send_request(req: ServiceRequest) -> Result<ServiceResponse, String> {
    #[cfg(target_os = "macos")]
    if let ServiceRequest::StartTunnel(p) | ServiceRequest::ReloadRules(p) = &req {
        if !p.system_wide
            && !matches!(exchange(ServiceRequest::Ping).await?,
            ServiceResponse::Pong { version } if version == env!("CARGO_PKG_VERSION"))
        {
            return Err("Обновите фоновую службу в настройках и повторите запуск.".into());
        }
    }
    #[cfg(target_os = "macos")]
    if matches!(req, ServiceRequest::StartTunnel(_) | ServiceRequest::ReloadRules(_)) {
        crate::guard::arm()?;
    }
    let stopping = matches!(req, ServiceRequest::StopTunnel);
    let result = exchange(req).await;
    #[cfg(target_os = "macos")]
    if stopping && matches!(&result, Ok(ServiceResponse::Status(s)) if s.state == TunnelState::Disconnected) {
        crate::guard::disarm();
    }
    result
}

async fn exchange(req: ServiceRequest) -> Result<ServiceResponse, String> {
    let encoded = format!(
        "{}\n",
        serde_json::to_string(&req).map_err(|e| format!("Ошибка сериализации IPC: {e}"))?
    );

    // Two 15 s starts, config validation, retry delay and child shutdown.
    let read_timeout = match req {
        ServiceRequest::StartTunnel(_)
        | ServiceRequest::ReloadRules(_)
        | ServiceRequest::StopTunnel => Duration::from_secs(55),
        _ => Duration::from_secs(3),
    };

    #[cfg(windows)]
    {
        use tokio::net::windows::named_pipe::ClientOptions;

        let connect_fut = async {
            let mut last_err = String::new();
            for _ in 0..4 {
                match ClientOptions::new().open(PIPE_NAME) {
                    Ok(client) => return Ok(client),
                    Err(e) => {
                        last_err = e.to_string();
                        // ERROR_PIPE_BUSY (231) -> brief wait
                        if e.raw_os_error() == Some(231) {
                            sleep(Duration::from_millis(50)).await;
                            continue;
                        }
                        break;
                    }
                }
            }
            Err(last_err)
        };

        let client = timeout(Duration::from_millis(500), connect_fut)
            .await
            .map_err(|_| "Фоновая служба ibr-proxy-service не отвечает".to_string())?
            .map_err(|e| format!("Фоновая служба недоступна ({e})"))?;

        let (reader, mut writer) = tokio::io::split(client);
        timeout(read_timeout, async {
            writer
                .write_all(encoded.as_bytes())
                .await
                .map_err(|e| format!("Ошибка записи в IPC: {e}"))?;
            writer
                .flush()
                .await
                .map_err(|e| format!("Ошибка flush IPC: {e}"))?;

            let mut lines = BufReader::new(reader).lines();
            let resp_line = lines
                .next_line()
                .await
                .map_err(|e| format!("Ошибка чтения ответа IPC: {e}"))?
                .ok_or_else(|| "Фоновая служба закрыла соединение".to_string())?;
            serde_json::from_str::<ServiceResponse>(&resp_line)
                .map_err(|e| format!("Ошибка разбора ответа IPC: {e}"))
        })
        .await
        .map_err(|_| "Таймаут ожидания ответа фоновой службы".to_string())?
    }

    #[cfg(unix)]
    {
        use tokio::net::UnixStream;

        let stream = timeout(Duration::from_millis(500), UnixStream::connect(SOCKET_PATH))
            .await
            .map_err(|_| "Фоновая служба ibr-proxy-service не отвечает".to_string())?
            .map_err(|e| format!("Фоновая служба недоступна ({e})"))?;

        let (reader, mut writer) = tokio::io::split(stream);
        timeout(read_timeout, async {
            writer
                .write_all(encoded.as_bytes())
                .await
                .map_err(|e| format!("Ошибка записи в IPC: {e}"))?;
            writer
                .flush()
                .await
                .map_err(|e| format!("Ошибка flush IPC: {e}"))?;

            let mut lines = BufReader::new(reader).lines();
            let resp_line = lines
                .next_line()
                .await
                .map_err(|e| format!("Ошибка чтения ответа IPC: {e}"))?
                .ok_or_else(|| "Фоновая служба закрыла соединение".to_string())?;
            serde_json::from_str::<ServiceResponse>(&resp_line)
                .map_err(|e| format!("Ошибка разбора ответа IPC: {e}"))
        })
        .await
        .map_err(|_| "Таймаут ожидания ответа фоновой службы".to_string())?
    }
}

pub async fn query_status_or_missing() -> TunnelStatusPayload {
    match send_request(ServiceRequest::GetStatus).await {
        Ok(ServiceResponse::Status(s)) => s,
        _ => TunnelStatusPayload {
            state: TunnelState::ServiceMissing,
            active_apps_count: 0,
            message: None,
            probe_port: None,
        },
    }
}

pub fn resolve_service_binary() -> Option<PathBuf> {
    let bin_name = if cfg!(windows) {
        "ibr-proxy-service.exe"
    } else {
        "ibr-proxy-service"
    };
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join(bin_name));
            candidates.push(dir.join("binaries").join(bin_name));
        }
    }
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    candidates.push(
        manifest_dir
            .join("..")
            .join("target")
            .join("debug")
            .join(bin_name),
    );
    candidates.push(
        manifest_dir
            .join("..")
            .join("target")
            .join("release")
            .join(bin_name),
    );
    candidates.into_iter().find(|p| p.is_file())
}

/// Triggers one-time UAC (Windows) or macOS admin prompt to register and start `ibr-proxy-service`.
pub async fn install_service_elevated() -> Result<TunnelStatusPayload, String> {
    let svc_exe = resolve_service_binary().ok_or_else(|| {
        "Не найден файл фоновой службы ibr-proxy-service. Переустановите приложение.".to_string()
    })?;

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;

        let exe_str = svc_exe.to_string_lossy().replace('\'', "''");
        let ps_cmd = format!(
            "Start-Process -FilePath '{}' -ArgumentList 'install' -Verb RunAs -Wait",
            exe_str
        );

        let status = tokio::task::spawn_blocking(move || {
            std::process::Command::new("powershell")
                .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &ps_cmd])
                .creation_flags(CREATE_NO_WINDOW)
                .status()
        })
        .await
        .map_err(|e| format!("Ошибка ожидания установщика службы: {e}"))?
        .map_err(|e| format!("Не удалось запустить установщик службы: {e}"))?;

        if !status.success() {
            return Err(
                "Установка фоновой службы отменена или не удалась. Подтвердите окно UAC (права администратора)."
                    .to_string(),
            );
        }
    }

    #[cfg(target_os = "macos")]
    {
        let exe_str = svc_exe.to_string_lossy().replace('"', "\\\"");
        let osa = format!(
            "do shell script \"\\\"{}\\\" install\" with administrator privileges",
            exe_str
        );
        let status = tokio::task::spawn_blocking(move || {
            std::process::Command::new("osascript")
                .args(["-e", &osa])
                .status()
        })
        .await
        .map_err(|e| format!("Ошибка ожидания авторизации macOS: {e}"))?
        .map_err(|e| format!("Не удалось запустить osascript: {e}"))?;

        if !status.success() {
            return Err("Установка фоновой службы отменена пользователем.".to_string());
        }
    }

    // Wait up to 5 seconds for service pipe/socket to come online
    for _ in 0..20 {
        if let Ok(ServiceResponse::Pong { .. }) = send_request(ServiceRequest::Ping).await {
            return Ok(query_status_or_missing().await);
        }
        sleep(Duration::from_millis(250)).await;
    }

    Err("Служба зарегистрирована, но ещё не ответила по IPC. Попробуйте нажать кнопку ещё раз через пару секунд.".to_string())
}
