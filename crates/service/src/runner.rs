use chrono::Utc;
use ibr_proxy_shared::ipc::TunnelStartPayload;
use ibr_proxy_shared::log_sanitizer::sanitize_log;
use ibr_proxy_shared::mihomo_config::{self, build_mihomo_config};
use ibr_proxy_shared::models::{TunnelState, TunnelStatusPayload};
use ibr_proxy_shared::singbox_config::{build_tun_config, strip_tun_ipv6};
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

const TUN_START_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_LOG_LINES: usize = 400;

/// Which core runs the tunnel. The system-wide mode uses mihomo where it is bundled.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Core {
    SingBox,
    Mihomo,
}

impl Core {
    fn name(self) -> &'static str {
        match self {
            Core::SingBox => "sing-box",
            Core::Mihomo => "mihomo",
        }
    }
}

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub struct TunnelController {
    inner: Mutex<RunnerInner>,
    lifecycle: Mutex<()>,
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
            lifecycle: Mutex::new(()),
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

    #[cfg(target_os = "macos")]
    async fn restore_dns(&self) {
        let line = match crate::mac_dns::platform::restore() {
            Ok(false) => return,
            Ok(true) => "Системный DNS возвращён.".to_string(),
            Err(e) => format!("Не удалось вернуть системный DNS: {e}"),
        };
        self.push_log(line, &[]).await;
    }

    pub async fn cleanup_orphans(&self) {
        #[cfg(target_os = "macos")]
        self.restore_dns().await;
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
        self.push_log(
            "Служба ibr-proxy-service запущена; выполнена очистка временных конфигов.".into(),
            &[],
        )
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
                return PathBuf::from(pd)
                    .join("su.increase.ibr-proxy")
                    .join("runtime");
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
            .map(|p| {
                p.selected_apps.len() + p.extra_process_names.len() + p.extra_path_regexes.len()
            })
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
        let _operation = self
            .lifecycle
            .try_lock()
            .map_err(|_| ("busy".into(), "Служба уже переключает туннель.".into()))?;
        if !is_reload || cfg!(target_os = "macos") {
            let running = self.inner.lock().await.child.as_mut()
                .is_some_and(|child| matches!(child.try_wait(), Ok(None)));
            if let Some(vpn_warn) = network_guard::check_conflicting_vpn(running) {
                if running {
                    return Err(("vpn_conflict".into(), vpn_warn));
                }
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
            guard.watchdog_port = None;
            guard.state = TunnelState::Connecting;
            guard.message = Some("Готовим виртуальный интерфейс TUN…".into());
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
                        if is_reload {
                            "обновлён"
                        } else {
                            "запущен"
                        },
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
        let Ok(_operation) = self.lifecycle.try_lock() else {
            return;
        };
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
        let _operation = self.lifecycle.lock().await;
        {
            let mut guard = self.inner.lock().await;
            guard.stopping_intentional = true;
            guard.state = TunnelState::Stopping;
            guard.message = Some("Останавливаем туннель...".into());
        }

        self.stop_child_only().await;
        #[cfg(target_os = "macos")]
        self.restore_dns().await;

        {
            let mut guard = self.inner.lock().await;
            guard.state = TunnelState::Disconnected;
            guard.message = None;
            guard.watchdog_port = None;
            guard.active_payload = None;
            guard.soft_bypass = false;
        }
        self.push_log(
            "Туннель штатно остановлен, временный конфиг удалён.".into(),
            &[],
        )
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
            // mihomo saves its fake-ip table only on a graceful exit
            #[cfg(unix)]
            if let Some(pid) = child.id() {
                let _ = Command::new("/bin/kill").arg(pid.to_string()).status().await;
                let _ = tokio::time::timeout(Duration::from_secs(2), child.wait()).await;
            }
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

        let mihomo = if payload.system_wide && mihomo_config::supports(&payload.profile) {
            resolve_core_binary("ibr-mihomo")
        } else {
            None
        };
        let (core, core_path) = match mihomo.as_deref() {
            Some(path) => (Core::Mihomo, path),
            None => (Core::SingBox, singbox_path),
        };
        #[cfg(target_os = "macos")]
        let dns = if core == Core::Mihomo {
            match crate::mac_dns::platform::current() {
                Ok(saved) => Some(saved),
                Err(e) => {
                    self.push_log(format!("Системный DNS не изменён: {e}"), &[])
                        .await;
                    None
                }
            }
        } else {
            self.restore_dns().await;
            None
        };
        #[cfg(target_os = "macos")]
        let nameservers = dns.as_ref().map(|d| d.resolvers.clone()).unwrap_or_default();
        #[cfg(not(target_os = "macos"))]
        let nameservers: Vec<String> = Vec::new();

        let mut cfg = match core {
            Core::Mihomo => build_mihomo_config(payload, port, soft_bypass, &nameservers),
            Core::SingBox => build_tun_config(payload, port, soft_bypass),
        };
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

        let mut result = self
            .start_checked(core, core_path, &cfg_path, payload, port)
            .await;
        // With IPv6 disabled in the OS sing-box cannot assign the address and exits.
        // There is no IPv6 traffic to capture then, so an IPv4-only TUN is enough.
        if core == Core::SingBox
            && matches!(&result, Err(e) if e.contains("set ipv6"))
            && strip_tun_ipv6(&mut cfg) {
            self.push_log("IPv6 в системе выключен — запускаем туннель только с IPv4.".into(), &[])
                .await;
            result = match std::fs::write(&cfg_path, cfg.to_string()) {
                Ok(()) => {
                    self.start_checked(core, core_path, &cfg_path, payload, port)
                        .await
                }
                Err(e) => Err(format!("Не удалось записать временный конфиг sing-box: {e}")),
            };
        }
        if result.is_err() {
            let _ = std::fs::remove_file(&cfg_path);
        }
        #[cfg(target_os = "macos")]
        if result.is_err() {
            self.restore_dns().await;
        } else if let Some(saved) = &dns {
            if let Err(e) = crate::mac_dns::platform::apply(saved) {
                self.push_log(format!("Не удалось сменить системный DNS: {e}"), &[])
                    .await;
            }
        }
        result
    }

    async fn stage(&self, message: String) {
        let mut guard = self.inner.lock().await;
        if guard.state == TunnelState::Connecting {
            guard.message = Some(message);
        }
    }

    async fn start_checked(
        self: &Arc<Self>,
        core: Core,
        core_path: &Path,
        cfg_path: &Path,
        payload: &TunnelStartPayload,
        port: u16,
    ) -> Result<u16, String> {
        let core_name = core.name();
        let core_dir = cfg_path.parent().unwrap_or(Path::new("."));
        self.stage(format!("Проверяем конфигурацию {core_name}…"))
            .await;
        let mut check = Command::new(core_path);
        match core {
            Core::SingBox => check.arg("check").arg("-c").arg(cfg_path),
            Core::Mihomo => check.arg("-t").arg("-d").arg(core_dir).arg("-f").arg(cfg_path),
        };
        check.kill_on_drop(true);
        #[cfg(windows)]
        check.creation_flags(CREATE_NO_WINDOW);
        let output = tokio::time::timeout(Duration::from_secs(8), check.output())
            .await
            .map_err(|_| format!("Проверка конфигурации {core_name} не завершилась за 8 с."))?
            .map_err(|e| format!("Не удалось проверить конфигурацию {core_name}: {e}"))?;
        let secrets = payload.secret.secret_values();
        if !output.status.success() {
            // mihomo reports config errors on stdout
            let text = [output.stdout.as_slice(), output.stderr.as_slice()].concat();
            let err = sanitize_log(&String::from_utf8_lossy(&text), &secrets);
            return Err(format!("Конфигурация {core_name} отклонена: {err}"));
        }

        let mut diagnostics = Vec::new();
        for attempt in 1..=2 {
            self.stage(format!("Запускаем TUN · попытка {attempt} из 2"))
                .await;
            let mut cmd = Command::new(core_path);
            match core {
                Core::SingBox => cmd.arg("run").arg("-c").arg(cfg_path),
                Core::Mihomo => cmd.arg("-d").arg(core_dir).arg("-f").arg(cfg_path),
            };
            cmd.stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .kill_on_drop(true);
            #[cfg(windows)]
            cmd.creation_flags(CREATE_NO_WINDOW);
            let mut child = cmd
                .spawn()
                .map_err(|e| format!("Не удалось запустить {core_name}: {e}"))?;
            let tail = Arc::new(Mutex::new(VecDeque::<String>::new()));
            // mihomo opens its local port even when the TUN fails, so its log decides.
            let (tun_tx, tun_rx) = tokio::sync::watch::channel(match core {
                Core::SingBox => Some(true),
                Core::Mihomo => None,
            });
            let tun_tx = Arc::new(tun_tx);
            let mut readers = Vec::new();
            let streams: Vec<Box<dyn tokio::io::AsyncRead + Unpin + Send>> = vec![
                Box::new(child.stdout.take().unwrap()),
                Box::new(child.stderr.take().unwrap()),
            ];
            for stream in streams {
                let ctrl = Arc::clone(self);
                let sec = secrets.clone();
                let tail = Arc::downgrade(&tail);
                let tun_tx = Arc::clone(&tun_tx);
                readers.push(tokio::spawn(async move {
                    let mut lines = BufReader::new(stream).lines();
                    while let Ok(Some(line)) = lines.next_line().await {
                        if core == Core::Mihomo {
                            if line.contains("[TUN] Tun adapter listening at") {
                                tun_tx.send_replace(Some(true));
                            } else if line.contains("Start TUN listening error") {
                                tun_tx.send_replace(Some(false));
                            }
                        }
                        ctrl.push_log(line.clone(), &sec).await;
                        if let Some(tail) = tail.upgrade() {
                            let clean = sanitize_log(&line, &sec);
                            let mut recent = tail.lock().await;
                            if recent.len() == 4 {
                                recent.pop_front();
                            }
                            recent.push_back(clean.chars().take(360).collect());
                        }
                    }
                }));
            }
            let started = tokio::time::Instant::now();
            let deadline = started + TUN_START_TIMEOUT;
            let mut last_second = None;
            let failure = loop {
                if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
                    break Some(format!(
                        "{core_name} завершился ({status}). Проверьте права службы и другие VPN."
                    ));
                }
                let tun_state = *tun_rx.borrow();
                if tun_state == Some(false) {
                    let _ = tokio::time::timeout(Duration::from_secs(2), child.kill()).await;
                    break Some(format!(
                        "{core_name} не смог создать TUN. Проверьте права службы и другие VPN."
                    ));
                }
                let elapsed = started.elapsed().as_secs();
                if last_second != Some(elapsed) {
                    self.stage(format!(
                        "Ожидаем готовности TUN · попытка {attempt} из 2 · {elapsed} из 15 с"
                    ))
                    .await;
                    last_second = Some(elapsed);
                }
                if tokio::time::Instant::now() >= deadline {
                    break None;
                }
                if tun_state == Some(true) && matches!(
                    tokio::time::timeout_at(deadline, TcpStream::connect(("127.0.0.1", port)))
                        .await,
                    Ok(Ok(_))
                ) {
                    let mut guard = self.inner.lock().await;
                    guard.child = Some(child);
                    guard.runtime_config_path = Some(cfg_path.to_owned());
                    guard.stopping_intentional = false;
                    return Ok(port);
                }
                sleep(Duration::from_millis(50)).await;
            };
            if failure.is_none() {
                tokio::time::timeout(Duration::from_secs(2), child.kill())
                    .await
                    .map_err(|_| format!("Не удалось остановить зависший процесс {core_name} за 2 с."))?
                    .map_err(|e| format!("Не удалось остановить {core_name}: {e}"))?;
            }
            for reader in readers {
                let _ = tokio::time::timeout(Duration::from_millis(250), reader).await;
            }
            let lines = tail.lock().await;
            let details = if lines.is_empty() {
                format!("{core_name} не записал сообщений.")
            } else {
                lines.iter().cloned().collect::<Vec<_>>().join("\n")
            };
            diagnostics.push(format!("Попытка {attempt}\n{details}"));
            if let Some(reason) = failure {
                return Err(format!("{reason}\n{}", diagnostics.join("\n")));
            }
            if attempt == 1 {
                let msg = "TUN не ответил за 15 с. Повторяем запуск…";
                self.push_log(msg.into(), &[]).await;
                self.stage(msg.into()).await;
                sleep(Duration::from_secs(1)).await;
            }
        }
        Err(format!("Таймаут запуска TUN. Обе попытки по 15 с завершились без ответа. Проверьте права службы и другие VPN.\n{}", diagnostics.join("\n")))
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
        let Ok(_operation) = self.lifecycle.try_lock() else {
            return;
        };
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
    resolve_core_binary("sing-box")
}

fn resolve_core_binary(name: &str) -> Option<PathBuf> {
    let bin_name = &if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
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

#[cfg(all(test, unix))]
mod startup_tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    struct Fixture(PathBuf);
    impl Fixture {
        fn new(script: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("ibr-start-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir(&dir).unwrap();
            let exe = dir.join("fake-core");
            std::fs::write(&exe, format!("#!/bin/sh\n{script}\n")).unwrap();
            std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o700)).unwrap();
            Self(dir)
        }

        async fn start(&self, ctrl: &Arc<TunnelController>, port: u16) -> Result<u16, String> {
            let payload = serde_json::from_value(serde_json::json!({
                "profile":{"id":"fixture","name":"Test","protocol":"http","host":"127.0.0.1","port":8080},
                "secret":{"password":"test-secret"}, "selected_apps":[], "extra_process_names":[],
                "extra_path_regexes":[], "kill_switch":true
            })).unwrap();
            ctrl.inner.lock().await.state = TunnelState::Connecting;
            ctrl.start_checked(
                Core::SingBox,
                &self.0.join("fake-core"),
                &self.0.join("test.json"),
                &payload,
                port,
            )
            .await
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    const STALL: &str = r#"
        [ "$1" = check ] && exit 0
        echo "waiting test-secret" >&2
        exec sleep 60
    "#;

    #[tokio::test]
    async fn timeout_retries_once_and_redacts_both_attempts() {
        let fixture = Fixture::new(STALL);
        let ctrl = TunnelController::new(true);
        let started = Instant::now();
        let error = fixture
            .start(&ctrl, find_free_local_port().unwrap())
            .await
            .unwrap_err();
        assert!(started.elapsed() >= Duration::from_secs(30));
        assert_eq!(error.matches("waiting ***").count(), 2);
        assert!(!error.contains("test-secret"));
        assert!(ctrl.inner.lock().await.child.is_none());
    }

    #[tokio::test]
    async fn second_attempt_can_succeed() {
        let fixture = Fixture::new(STALL);
        let ctrl = TunnelController::new(true);
        let port = find_free_local_port().unwrap();
        let monitor = async {
            loop {
                let msg = ctrl.get_status().await.message.unwrap_or_default();
                if msg.contains("попытка 2") {
                    break;
                }
                sleep(Duration::from_millis(30)).await;
            }
            TcpListener::bind(("127.0.0.1", port)).unwrap()
        };
        let (result, _listener) = tokio::join!(
            fixture.start(&ctrl, port),
            tokio::time::timeout(Duration::from_secs(25), monitor)
        );
        assert_eq!(result.unwrap(), port);
        ctrl.stop_tunnel().await;
    }

    #[tokio::test]
    async fn invalid_config_and_early_exit_are_not_retried() {
        for script in [
            "echo test-secret >&2; exit 1",
            "[ \"$1\" = check ] && exit 0; echo test-secret >&2; exit 2",
        ] {
            let fixture = Fixture::new(script);
            let ctrl = TunnelController::new(true);
            let error = fixture
                .start(&ctrl, find_free_local_port().unwrap())
                .await
                .unwrap_err();
            assert!(error.contains("***"));
            assert!(!error.contains("test-secret"));
            assert!(!error.contains("Попытка 2"));
        }
    }
}
