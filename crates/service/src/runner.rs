use chrono::Utc;
use ibr_proxy_shared::ipc::TunnelStartPayload;
use ibr_proxy_shared::log_sanitizer::sanitize_log;
use ibr_proxy_shared::models::{TunnelState, TunnelStatusPayload};
use ibr_proxy_shared::singbox_config::build_tun_config;
use std::collections::VecDeque;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::net::TcpStream;
use tokio::process::{Child, Command};
use tokio::sync::Mutex;
use tokio::time::sleep;

use crate::network_guard;

const MAX_LOG_LINES: usize = 400;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub struct TunnelController {
    inner: Mutex<RunnerInner>,
}

struct RunnerInner {
    state: TunnelState,
    message: Option<String>,
    child: Option<Child>,
    runtime_config_path: Option<PathBuf>,
    watchdog_port: Option<u16>,
    active_payload: Option<TunnelStartPayload>,
    soft_bypass: bool,
    logs: VecDeque<String>,
    recent_restarts: VecDeque<Instant>,
    stopping_intentional: bool,
    console_mode: bool,
}

impl TunnelController {
    pub fn new(console_mode: bool) -> Arc<Self> {
        let ctrl = Arc::new(Self {
            inner: Mutex::new(RunnerInner {
                state: TunnelState::Disconnected,
                message: None,
                child: None,
                runtime_config_path: None,
                watchdog_port: None,
                active_payload: None,
                soft_bypass: false,
                logs: VecDeque::with_capacity(MAX_LOG_LINES),
                recent_restarts: VecDeque::new(),
                stopping_intentional: false,
                console_mode,
            }),
        });
        ctrl
    }

    pub async fn cleanup_orphans(&self) {
        let runtime_dir = self.runtime_dir().await;
        if let Ok(entries) = std::fs::read_dir(&runtime_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .map(|n| n.starts_with("singbox-") && n.ends_with(".json"))
                    .unwrap_or(false)
                {
                    let _ = std::fs::remove_file(&path);
                }
            }
        }
        self.push_log("Служба ibr-proxy-service запущена; выполнена очистка временных конфигов.".into(), &[])
            .await;
    }

    async fn runtime_dir(&self) -> PathBuf {
        let console_mode = self.inner.lock().await.console_mode;
        if console_mode {
            return std::env::temp_dir().join("ibr-proxy-service-runtime");
        }
        #[cfg(windows)]
        {
            if let Ok(pd) = std::env::var("ProgramData") {
                return PathBuf::from(pd).join("su.increase.ibr-proxy").join("runtime");
            }
        }
        #[cfg(target_os = "macos")]
        {
            return PathBuf::from("/Library/Application Support/su.increase.ibr-proxy/runtime");
        }
        std::env::temp_dir().join("ibr-proxy-service-runtime")
    }

    pub async fn push_log(&self, line: String, secrets: &[String]) {
        let sanitized = sanitize_log(&line, secrets);
        let ts = Utc::now().format("%H:%M:%S");
        let formatted = format!("[{ts}] {sanitized}");
        let mut guard = self.inner.lock().await;
        if guard.logs.len() >= MAX_LOG_LINES {
            guard.logs.pop_front();
        }
        guard.logs.push_back(formatted);
    }

    pub async fn get_logs(&self, max_lines: usize) -> Vec<String> {
        let guard = self.inner.lock().await;
        let len = guard.logs.len();
        let skip = len.saturating_sub(max_lines.min(MAX_LOG_LINES));
        guard.logs.iter().skip(skip).cloned().collect()
    }

    pub async fn get_status(&self) -> TunnelStatusPayload {
        let guard = self.inner.lock().await;
        let active_apps_count = guard
            .active_payload
            .as_ref()
            .map(|p| p.selected_apps.len() + p.extra_process_names.len() + p.extra_path_regexes.len())
            .unwrap_or(0);
        TunnelStatusPayload {
            state: guard.state.clone(),
            active_apps_count,
            message: guard.message.clone(),
            probe_port: guard.watchdog_port,
        }
    }

    pub async fn start_or_reload(
        self: &Arc<Self>,
        payload: TunnelStartPayload,
        is_reload: bool,
    ) -> Result<TunnelStatusPayload, (String, String)> {
        if !is_reload {
            if let Some(vpn_warn) = network_guard::check_conflicting_vpn() {
                let mut guard = self.inner.lock().await;
                guard.state = TunnelState::Error;
                guard.message = Some(vpn_warn.clone());
                return Err(("vpn_conflict".into(), vpn_warn));
            }
        }

        let singbox = resolve_singbox_binary().ok_or_else(|| {
            (
                "missing_singbox".into(),
                "Не найден бинарник ядра sing-box рядом со службой.".into(),
            )
        })?;

        self.stop_child_only().await;

        {
            let mut guard = self.inner.lock().await;
            guard.stopping_intentional = false;
            guard.soft_bypass = false;
            guard.active_payload = Some(payload.clone());
            if !is_reload {
                guard.state = TunnelState::Connecting;
                guard.message = Some("Поднимаем виртуальный адаптер TUN...".into());
            }
        }

        match self.spawn_singbox_locked(&singbox, &payload, false).await {
            Ok(port) => {
                let mut guard = self.inner.lock().await;
                guard.state = TunnelState::Active;
                guard.watchdog_port = Some(port);
                guard.message = None;
                drop(guard);

                self.push_log(
                    format!(
                        "Туннель {} для профиля '{}' (порт мониторинга 127.0.0.1:{}).",
                        if is_reload { "обновлён" } else { "запущен" },
                        payload.profile.name,
                        port
                    ),
                    &payload.secret.secret_values(),
                )
                .await;

                Ok(self.get_status().await)
            }
            Err(err_msg) => {
                let mut guard = self.inner.lock().await;
                guard.state = TunnelState::Error;
                guard.message = Some(err_msg.clone());
                guard.watchdog_port = None;
                drop(guard);

                self.push_log(
                    format!("Ошибка запуска sing-box: {err_msg}"),
                    &payload.secret.secret_values(),
                )
                .await;
                Err(("start_failed".into(), err_msg))
            }
        }
    }

    pub async fn apply_soft_bypass(self: &Arc<Self>, enable_bypass: bool) {
        let Some(payload) = ({
            let guard = self.inner.lock().await;
            if guard.soft_bypass == enable_bypass {
                return;
            }
            guard.active_payload.clone()
        }) else {
            return;
        };

        if payload.kill_switch {
            return;
        }
        let Some(singbox) = resolve_singbox_binary() else {
            return;
        };

        self.stop_child_only().await;
        if let Ok(port) = self
            .spawn_singbox_locked(&singbox, &payload, enable_bypass)
            .await
        {
            let mut guard = self.inner.lock().await;
            guard.soft_bypass = enable_bypass;
            guard.watchdog_port = Some(port);
        }
    }

    pub async fn stop_tunnel(&self) -> TunnelStatusPayload {
        {
            let mut guard = self.inner.lock().await;
            guard.stopping_intentional = true;
            guard.state = TunnelState::Stopping;
            guard.message = Some("Останавливаем туннель...".into());
        }

        self.stop_child_only().await;

        {
            let mut guard = self.inner.lock().await;
            guard.state = TunnelState::Disconnected;
            guard.message = None;
            guard.watchdog_port = None;
            guard.active_payload = None;
            guard.soft_bypass = false;
        }
        self.push_log("Туннель штатно остановлен, временный конфиг удалён.".into(), &[])
            .await;

        self.get_status().await
    }

    async fn stop_child_only(&self) {
        let (child_opt, cfg_opt) = {
            let mut guard = self.inner.lock().await;
            guard.stopping_intentional = true;
            (guard.child.take(), guard.runtime_config_path.take())
        };

        if let Some(mut child) = child_opt {
            let _ = child.kill().await;
            let _ = tokio::time::timeout(Duration::from_secs(2), child.wait()).await;
        }
        if let Some(cfg_path) = cfg_opt {
            let _ = std::fs::remove_file(&cfg_path);
        }
    }

    async fn spawn_singbox_locked(
        self: &Arc<Self>,
        singbox_path: &Path,
        payload: &TunnelStartPayload,
        soft_bypass: bool,
    ) -> Result<u16, String> {
        let port = find_free_local_port()?;
        let runtime_dir = self.runtime_dir().await;
        std::fs::create_dir_all(&runtime_dir)
            .map_err(|e| format!("Не удалось создать runtime-папку: {e}"))?;

        let cfg = build_tun_config(payload, port, soft_bypass);
        let cfg_path = runtime_dir.join(format!("singbox-{}.json", uuid::Uuid::new_v4()));
        let cfg_text = serde_json::to_string_pretty(&cfg)
            .map_err(|e| format!("Ошибка сериализации конфига sing-box: {e}"))?;

        std::fs::write(&cfg_path, &cfg_text)
            .map_err(|e| format!("Не удалось записать временный конфиг sing-box: {e}"))?;

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&cfg_path, std::fs::Permissions::from_mode(0o600));
        }

        // Pre-validate with `sing-box check -c`
        let mut check_cmd = std::process::Command::new(singbox_path);
        check_cmd.arg("check").arg("-c").arg(&cfg_path);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            check_cmd.creation_flags(CREATE_NO_WINDOW);
        }
        let check_out = check_cmd
            .output()
            .map_err(|e| format!("Не удалось выполнить проверку конфига sing-box: {e}"))?;
        if !check_out.status.success() {
            let err = sanitize_log(
                &String::from_utf8_lossy(&check_out.stderr),
                &payload.secret.secret_values(),
            );
            let _ = std::fs::remove_file(&cfg_path);
            return Err(format!("Конфигурация sing-box отклонена: {err}"));
        }

        let mut cmd = Command::new(singbox_path);
        cmd.arg("run")
            .arg("-c")
            .arg(&cfg_path)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        #[cfg(windows)]
        {
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        let mut child = cmd.spawn().map_err(|e| {
            let _ = std::fs::remove_file(&cfg_path);
            format!("Не удалось запустить процесс sing-box: {e}")
        })?;

        let secrets = payload.secret.secret_values();
        if let Some(stdout) = child.stdout.take() {
            let ctrl = Arc::clone(self);
            let sec = secrets.clone();
            tokio::spawn(async move {
                let mut reader = BufReader::new(stdout).lines();
                while let Ok(Some(line)) = reader.next_line().await {
                    ctrl.push_log(line, &sec).await;
                }
            });
        }
        if let Some(stderr) = child.stderr.take() {
            let ctrl = Arc::clone(self);
            let sec = secrets.clone();
            tokio::spawn(async move {
                let mut reader = BufReader::new(stderr).lines();
                while let Ok(Some(line)) = reader.next_line().await {
                    ctrl.push_log(line, &sec).await;
                }
            });
        }

        // Wait up to 3.5s for watchdog localhost port to open
        let deadline = Instant::now() + Duration::from_millis(3500);
        loop {
            if let Ok(Some(exit_status)) = child.try_wait() {
                let _ = std::fs::remove_file(&cfg_path);
                let recent = self.get_logs(5).await.join(" | ");
                return Err(format!(
                    "sing-box аварийно завершился ({exit_status}). Проверьте права службы или конфликт VPN. {recent}"
                ));
            }
            if TcpStream::connect(("127.0.0.1", port)).await.is_ok() {
                break;
            }
            if Instant::now() >= deadline {
                let _ = child.kill().await;
                let _ = child.wait().await;
                let _ = std::fs::remove_file(&cfg_path);
                return Err("Таймаут запуска виртуального интерфейса TUN (3.5 сек).".into());
            }
            sleep(Duration::from_millis(50)).await;
        }

        let mut guard = self.inner.lock().await;
        guard.child = Some(child);
        guard.runtime_config_path = Some(cfg_path);
        guard.stopping_intentional = false;
        Ok(port)
    }

    /// Called periodically by the watchdog loop to auto-restart crashed sing-box children (<500ms).
    pub async fn supervise_child(self: &Arc<Self>) {
        let should_restart = {
            let mut guard = self.inner.lock().await;
            if guard.stopping_intentional
                || !matches!(guard.state, TunnelState::Active | TunnelState::Degraded)
            {
                return;
            }
            let Some(child) = guard.child.as_mut() else {
                return;
            };
            match child.try_wait() {
                Ok(Some(status)) => {
                    guard.child = None;
                    if let Some(p) = guard.runtime_config_path.take() {
                        let _ = std::fs::remove_file(p);
                    }
                    let now = Instant::now();
                    while let Some(&front) = guard.recent_restarts.front() {
                        if now.duration_since(front) > Duration::from_secs(30) {
                            guard.recent_restarts.pop_front();
                        } else {
                            break;
                        }
                    }
                    if guard.recent_restarts.len() >= 3 {
                        guard.state = TunnelState::Error;
                        guard.message = Some(format!(
                            "Ядро sing-box завершилось 3 раза подряд ({status}). Нажмите «Повторить» или скопируйте лог диагностики."
                        ));
                        None
                    } else {
                        guard.recent_restarts.push_back(now);
                        guard.active_payload.clone()
                    }
                }
                _ => None,
            }
        };

        if let Some(payload) = should_restart {
            self.push_log(
                "Обнаружено неожиданное завершение sing-box — выполняем автоперезапуск...".into(),
                &[],
            )
            .await;
            sleep(Duration::from_millis(250)).await;
            let _ = self.start_or_reload(payload, true).await;
        }
    }

    pub async fn set_degraded(&self, degraded: bool, msg: Option<String>) {
        let mut guard = self.inner.lock().await;
        if degraded && guard.state == TunnelState::Active {
            guard.state = TunnelState::Degraded;
            guard.message = msg;
        } else if !degraded && guard.state == TunnelState::Degraded {
            guard.state = TunnelState::Active;
            guard.message = None;
        }
    }

    pub async fn watchdog_snapshot(&self) -> Option<(TunnelState, u16, bool)> {
        let guard = self.inner.lock().await;
        let port = guard.watchdog_port?;
        let kill_switch = guard
            .active_payload
            .as_ref()
            .map(|p| p.kill_switch)
            .unwrap_or(true);
        Some((guard.state.clone(), port, kill_switch))
    }

    /// Softly restarts the sing-box process after sustained probe failures to recover
    /// from laptop sleep/wake or Wi-Fi interface switches (Edge Case #8).
    pub async fn bounce_active_tunnel_for_network_recovery(self: &Arc<Self>) {
        let (payload, soft_bypass) = {
            let guard = self.inner.lock().await;
            let Some(p) = guard.active_payload.clone() else {
                return;
            };
            (p, guard.soft_bypass)
        };
        let Some(singbox) = resolve_singbox_binary() else {
            return;
        };
        self.push_log(
            "Переинициализируем сетевой туннель после смены сети / пробуждения...".into(),
            &[],
        )
        .await;
        self.stop_child_only().await;
        if let Ok(port) = self
            .spawn_singbox_locked(&singbox, &payload, soft_bypass)
            .await
        {
            let mut guard = self.inner.lock().await;
            guard.watchdog_port = Some(port);
        }
    }
}

fn find_free_local_port() -> Result<u16, String> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|e| format!("Не удалось выделить локальный порт мониторинга: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("Ошибка получения порта: {e}"))?
        .port();
    drop(listener);
    Ok(port)
}

pub fn resolve_singbox_binary() -> Option<PathBuf> {
    let bin_name = if cfg!(windows) {
        "sing-box.exe"
    } else {
        "sing-box"
    };
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join(bin_name));
            candidates.push(dir.join("binaries").join(bin_name));
            if let Some(parent) = dir.parent() {
                candidates.push(parent.join("binaries").join(bin_name));
                if let Some(grand) = parent.parent() {
                    candidates.push(grand.join("src-tauri").join("binaries").join(bin_name));
                }
            }
        }
    }
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    candidates.push(
        manifest_dir
            .join("..")
            .join("..")
            .join("src-tauri")
            .join("binaries")
            .join(bin_name),
    );
    candidates.into_iter().find(|p| p.is_file())
}
