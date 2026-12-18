use ibr_proxy_shared::ipc::{ServiceRequest, ServiceResponse};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::watch;

use crate::runner::TunnelController;

#[allow(dead_code)]
pub const DEFAULT_WINDOWS_PIPE: &str = r"\\.\pipe\ibr-proxy-service";
#[allow(dead_code)]
pub const DEFAULT_UNIX_SOCKET: &str = "/var/run/ibr-proxy.sock";

async fn handle_request(
    ctrl: &Arc<TunnelController>,
    req: ServiceRequest,
) -> ServiceResponse {
    match req {
        ServiceRequest::Ping => ServiceResponse::Pong {
            version: env!("CARGO_PKG_VERSION").to_string(),
        },
        ServiceRequest::GetStatus => ServiceResponse::Status(ctrl.get_status().await),
        ServiceRequest::StartTunnel(payload) => match ctrl.start_or_reload(payload, false).await {
            Ok(status) => ServiceResponse::Status(status),
            Err((code, message)) => ServiceResponse::Error { code, message },
        },
        ServiceRequest::ReloadRules(payload) => match ctrl.start_or_reload(payload, true).await {
            Ok(status) => ServiceResponse::Status(status),
            Err((code, message)) => ServiceResponse::Error { code, message },
        },
        ServiceRequest::StopTunnel => ServiceResponse::Status(ctrl.stop_tunnel().await),
        ServiceRequest::GetLogs { lines } => ServiceResponse::Logs(ctrl.get_logs(lines).await),
    }
}

async fn serve_connection<S>(stream: S, ctrl: Arc<TunnelController>)
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let (reader, mut writer) = tokio::io::split(stream);
    let mut lines = BufReader::new(reader).lines();

    while let Ok(Some(line)) = lines.next_line().await {
        if line.trim().is_empty() {
            continue;
        }
        let response = match serde_json::from_str::<ServiceRequest>(&line) {
            Ok(req) => handle_request(&ctrl, req).await,
            Err(e) => ServiceResponse::Error {
                code: "bad_request".into(),
                message: format!("Некорректный IPC-запрос: {e}"),
            },
        };
        if let Ok(mut encoded) = serde_json::to_string(&response) {
            encoded.push('\n');
            if writer.write_all(encoded.as_bytes()).await.is_err() {
                break;
            }
            let _ = writer.flush().await;
        }
    }
}

#[cfg(windows)]
pub async fn run_ipc_server(
    pipe_name: &str,
    ctrl: Arc<TunnelController>,
    mut shutdown: watch::Receiver<bool>,
) -> Result<(), String> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Authorization::{
        ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
    };
    use windows_sys::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};

    // SDDL: Full Control for SYSTEM (SY) and Administrators (BA); Read/Write for local Authenticated Users (AU).
    // Combined with reject_remote_clients(true), this allows unprivileged local GUI users to talk to SYSTEM service safely.
    fn create_pipe_instance(name: &str, first_instance: bool) -> Result<NamedPipeServer, String> {
        let sddl = "D:(A;;GA;;;SY)(A;;GA;;;BA)(A;;GRGW;;;AU)";
        let sddl_wide: Vec<u16> = OsStr::new(sddl)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();

        let mut sd: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
        let ok = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl_wide.as_ptr(),
                SDDL_REVISION_1,
                &mut sd,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 || sd.is_null() {
            return Err("Не удалось создать SECURITY_DESCRIPTOR (SDDL) для Named Pipe".into());
        }

        let mut sa = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: sd,
            bInheritHandle: 0,
        };

        let mut opts = ServerOptions::new();
        opts.first_pipe_instance(first_instance)
            .reject_remote_clients(true);

        let res = unsafe { opts.create_with_security_attributes_raw(name, &mut sa as *mut _ as *mut _) };
        unsafe {
            LocalFree(sd);
        }

        res.map_err(|e| format!("Не удалось создать Named Pipe {name}: {e}"))
    }

    let mut server = create_pipe_instance(pipe_name, true)?;
    loop {
        tokio::select! {
            _ = shutdown.changed() => {
                if *shutdown.borrow() {
                    break;
                }
            }
            connect_res = server.connect() => {
                match connect_res {
                    Ok(()) => {
                        let connected = server;
                        let ctrl_clone = Arc::clone(&ctrl);
                        tokio::spawn(async move {
                            serve_connection(connected, ctrl_clone).await;
                        });
                        server = create_pipe_instance(pipe_name, false)?;
                    }
                    Err(e) => {
                        ctrl.push_log(format!("Ошибка подключения Named Pipe: {e}"), &[]).await;
                        tokio::time::sleep(Duration::from_millis(100)).await;
                        server = create_pipe_instance(pipe_name, false)?;
                    }
                }
            }
        }
    }
    Ok(())
}

#[cfg(unix)]
pub async fn run_ipc_server(
    socket_path: &str,
    ctrl: Arc<TunnelController>,
    mut shutdown: watch::Receiver<bool>,
) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    use tokio::net::UnixListener;

    let _ = std::fs::remove_file(socket_path);
    let listener = UnixListener::bind(socket_path)
        .map_err(|e| format!("Не удалось открыть Unix Socket {socket_path}: {e}"))?;
    let _ = std::fs::set_permissions(socket_path, std::fs::Permissions::from_mode(0o666));

    loop {
        tokio::select! {
            _ = shutdown.changed() => {
                if *shutdown.borrow() {
                    break;
                }
            }
            accept_res = listener.accept() => {
                if let Ok((stream, _)) = accept_res {
                    let ctrl_clone = Arc::clone(&ctrl);
                    tokio::spawn(async move {
                        serve_connection(stream, ctrl_clone).await;
                    });
                }
            }
        }
    }
    let _ = std::fs::remove_file(socket_path);
    Ok(())
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use tokio::net::windows::named_pipe::ClientOptions;

    #[tokio::test]
    async fn named_pipe_sddl_json_rpc_roundtrip() {
        let pipe = format!(r"\\.\pipe\ibr-proxy-test-{}", uuid::Uuid::new_v4());
        let ctrl = TunnelController::new(true);
        let (tx, rx) = watch::channel(false);

        let pipe_srv = pipe.clone();
        let ctrl_srv = Arc::clone(&ctrl);
        let server_task = tokio::spawn(async move {
            let _ = run_ipc_server(&pipe_srv, ctrl_srv, rx).await;
        });

        // Give server a moment to create pipe
        tokio::time::sleep(Duration::from_millis(80)).await;

        let client = ClientOptions::new()
            .open(&pipe)
            .expect("failed to connect to SDDL Named Pipe");
        let (reader, mut writer) = tokio::io::split(client);
        let mut lines = BufReader::new(reader).lines();

        // 1. Ping -> Pong
        let ping_req = format!("{}\n", serde_json::to_string(&ServiceRequest::Ping).unwrap());
        writer.write_all(ping_req.as_bytes()).await.unwrap();
        writer.flush().await.unwrap();
        let resp1: ServiceResponse =
            serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
        assert!(matches!(resp1, ServiceResponse::Pong { .. }));

        // 2. GetStatus -> Disconnected
        let st_req = format!(
            "{}\n",
            serde_json::to_string(&ServiceRequest::GetStatus).unwrap()
        );
        writer.write_all(st_req.as_bytes()).await.unwrap();
        writer.flush().await.unwrap();
        let resp2: ServiceResponse =
            serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
        match resp2 {
            ServiceResponse::Status(s) => {
                assert_eq!(s.state, ibr_proxy_shared::models::TunnelState::Disconnected);
            }
            other => panic!("unexpected response: {:?}", other),
        }

        let _ = tx.send(true);
        let _ = server_task.await;
    }
}
