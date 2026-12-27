use directories::BaseDirs;
use ibr_proxy_shared::models::{ProfileSecret, ProxyProfile};
use ibr_proxy_shared::singbox_config::build_local_gateway_config;
use serde::Serialize;
use std::collections::BTreeMap;
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use tokio::net::TcpStream;
use tokio::sync::Mutex;
use tokio::time::sleep;

#[cfg(not(target_os = "macos"))]
use crate::prober;
use crate::vibe_apps::{LaunchKind, VibeAppItem};

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
#[cfg(windows)]
const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;

#[derive(Debug, Clone, Default, Serialize)]
pub struct GatewayStatus {
    pub active: bool,
    pub port: Option<u16>,
    pub profile_id: Option<String>,
    pub launched_apps: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum LaunchAppResponse {
    Launched {
        gateway: GatewayStatus,
        message: String,
    },
    AlreadyRunning {
        app_id: String,
        app_name: String,
        message: String,
    },
}

struct GatewayInner {
    child: Option<Child>,
    config_path: Option<PathBuf>,
    port: Option<u16>,
    profile_id: Option<String>,
    launched_apps: BTreeMap<String, Vec<Child>>,
}

impl Default for GatewayInner {
    fn default() -> Self {
        Self {
            child: None,
            config_path: None,
            port: None,
            profile_id: None,
            launched_apps: BTreeMap::new(),
        }
    }
}

impl Drop for GatewayInner {
    fn drop(&mut self) {
        self.stop_child();
    }
}

impl GatewayInner {
    fn is_child_alive(&mut self) -> bool {
        if let Some(child) = self.child.as_mut() {
            match child.try_wait() {
                Ok(None) => return true,
                _ => {
                    self.child = None;
                    if let Some(p) = self.config_path.take() {
                        let _ = std::fs::remove_file(p);
                    }
                    return false;
                }
            }
        }
        false
    }

    fn stop_child(&mut self) {
        if let Some(mut child) = self.child.take() {
            #[cfg(not(target_os = "macos"))]
            let _ = child.kill();
            #[cfg(target_os = "macos")]
            drop(child.stdin.take());
            let _ = child.wait();
        }
        if let Some(path) = self.config_path.take() {
            let _ = std::fs::remove_file(path);
        }
    }

    fn prune_apps(&mut self) {
        // A second launch may just focus an existing instance and exit immediately.
        self.launched_apps.retain(|_, processes| {
            processes.retain_mut(|child| !matches!(child.try_wait(), Ok(Some(_))));
            !processes.is_empty()
        });
    }

    fn snapshot(&mut self) -> GatewayStatus {
        self.prune_apps();
        let active = self.is_child_alive();
        GatewayStatus {
            active,
            port: if active { self.port } else { None },
            profile_id: if active { self.profile_id.clone() } else { None },
            launched_apps: if active {
                self.launched_apps.keys().cloned().collect()
            } else {
                Vec::new()
            },
        }
    }
}

pub struct LocalGateway {
    inner: Mutex<GatewayInner>,
}

impl Default for LocalGateway {
    fn default() -> Self {
        Self {
            inner: Mutex::new(GatewayInner::default()),
        }
    }
}

impl LocalGateway {
    pub async fn status(&self) -> GatewayStatus {
        let mut guard = self.inner.lock().await;
        guard.snapshot()
    }

    pub async fn stop(&self) -> GatewayStatus {
        let mut guard = self.inner.lock().await;
        guard.stop_child();
        guard.profile_id = None;
        guard.launched_apps.clear();
        guard.snapshot()
    }

    pub async fn ensure_running(
        &self,
        profile: &ProxyProfile,
        secret: &ProfileSecret,
    ) -> Result<u16, String> {
        let mut guard = self.inner.lock().await;
        if guard.is_child_alive() && guard.profile_id.as_deref() == Some(profile.id.as_str()) {
            if let Some(port) = guard.port {
                return Ok(port);
            }
        }
        self.spawn_locked(&mut guard, profile, secret).await
    }

    pub async fn reload_if_running(
        &self,
        profile: &ProxyProfile,
        secret: &ProfileSecret,
    ) -> Result<(), String> {
        let mut guard = self.inner.lock().await;
        if !guard.is_child_alive() {
            return Ok(());
        }
        let _ = self.spawn_locked(&mut guard, profile, secret).await?;
        Ok(())
    }

    async fn spawn_locked(
        &self,
        guard: &mut GatewayInner,
        profile: &ProxyProfile,
        secret: &ProfileSecret,
    ) -> Result<u16, String> {
        #[cfg(not(target_os = "macos"))]
        let singbox = prober::resolve_singbox_binary().ok_or_else(|| {
            "Не найден бинарник ядра sing-box для запуска локального шлюза.".to_string()
        })?;

        guard.stop_child();

        // Keep the same local port across profile hot-reloads so running apps switch seamlessly
        let port = match guard.port {
            Some(prev) if is_local_port_free(prev) => prev,
            _ => pick_gateway_port()?,
        };

        let cfg = build_local_gateway_config(profile, secret, port);
        let cfg_path =
            std::env::temp_dir().join(format!("ibr-gateway-{}.json", uuid::Uuid::new_v4()));
        let cfg_json = serde_json::to_string_pretty(&cfg)
            .map_err(|e| format!("Ошибка сериализации конфига шлюза: {e}"))?;
        std::fs::write(&cfg_path, cfg_json)
            .map_err(|e| format!("Не удалось записать временный конфиг шлюза: {e}"))?;

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&cfg_path, std::fs::Permissions::from_mode(0o600));
        }

        #[cfg(target_os = "macos")]
        let mut cmd = {
            let mut wrapper = Command::new(std::env::current_exe().map_err(|e| e.to_string())?);
            wrapper.arg("--guard-gateway").arg(cfg_path.file_name().unwrap());
            wrapper
        };
        #[cfg(not(target_os = "macos"))]
        let mut cmd = Command::new(&singbox);
        #[cfg(not(target_os = "macos"))]
        cmd.arg("run").arg("-c").arg(&cfg_path);
        cmd.stdin(if cfg!(target_os = "macos") { Stdio::piped() } else { Stdio::null() })
            .stdout(Stdio::null())
            .stderr(Stdio::null());

        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        let mut child = cmd.spawn().map_err(|e| {
            let _ = std::fs::remove_file(&cfg_path);
            format!("Не удалось запустить локальный шлюз sing-box: {e}")
        })?;

        let deadline = Instant::now() + Duration::from_millis(2500);
        loop {
            if let Ok(Some(st)) = child.try_wait() {
                let _ = std::fs::remove_file(&cfg_path);
                return Err(format!(
                    "Локальный шлюз sing-box завершился с ошибкой ({st}). Проверьте профиль прокси."
                ));
            }
            if TcpStream::connect(("127.0.0.1", port)).await.is_ok() {
                break;
            }
            if Instant::now() >= deadline {
                #[cfg(not(target_os = "macos"))]
            let _ = child.kill();
            #[cfg(target_os = "macos")]
            drop(child.stdin.take());
                let _ = child.wait();
                let _ = std::fs::remove_file(&cfg_path);
                return Err("Таймаут запуска локального прокси-шлюза (2.5 сек).".into());
            }
            sleep(Duration::from_millis(40)).await;
        }

        guard.child = Some(child);
        guard.config_path = Some(cfg_path);
        guard.port = Some(port);
        guard.profile_id = Some(profile.id.clone());
        Ok(port)
    }

    pub async fn check_restart(
        &self, item: &VibeAppItem, system_proxy_active: bool, force_restart: bool,
    ) -> Result<Option<LaunchAppResponse>, String> {
        if !item.installed {
            return Err(format!("{} не установлен на компьютере.", item.name));
        }

        // Single-instance check for Electron / GUI apps before opening a second window
        if matches!(item.launch_kind, LaunchKind::ElectronApp | LaunchKind::EnvGuiApp) {
            if let Some(proc_name) = item.process_name.as_deref() {
                let launched_by_us = {
                    let mut guard = self.inner.lock().await;
                    guard.prune_apps();
                    guard.launched_apps.contains_key(&item.id)
                };
                if !system_proxy_active && !launched_by_us && is_process_running(proc_name) {
                    if !force_restart {
                        return Ok(Some(LaunchAppResponse::AlreadyRunning {
                            app_id: item.id.clone(),
                            app_name: item.name.clone(),
                            message: format!(
                                "{} уже запущен. Перезапустить через прокси?",
                                item.name
                            ),
                        }));
                    }
                    terminate_process_gracefully(proc_name).await;
                }
            }
        }

        Ok(None)
    }

    pub async fn launch_app_item(
        &self,
        item: &VibeAppItem,
        profile: &ProxyProfile,
        secret: &ProfileSecret,
    ) -> Result<LaunchAppResponse, String> {
        let port = self.ensure_running(profile, secret).await?;
        let envs = build_proxy_env_vars(port);

        let process = match item.launch_kind {
            LaunchKind::ElectronApp => {
                let target = item
                    .target_path
                    .as_deref()
                    .ok_or_else(|| format!("Не найден путь к {}", item.name))?;
                spawn_gui_app(target, port, true, &envs)?
            }
            LaunchKind::EnvGuiApp => {
                let target = item
                    .target_path
                    .as_deref()
                    .ok_or_else(|| format!("Не найден путь к {}", item.name))?;
                spawn_gui_app(target, port, false, &envs)?
            }
            LaunchKind::IsolatedBrowser => {
                let target = item
                    .target_path
                    .as_deref()
                    .ok_or_else(|| "Не найден установленный Chromium-браузер.".to_string())?;
                spawn_isolated_browser(target, port, &envs)?
            }
            LaunchKind::CliAgent => {
                #[cfg(target_os = "macos")]
                let cli_cmd = item.target_path.as_deref()
                    .ok_or_else(|| format!("Не найден путь к {}", item.name))?;
                #[cfg(not(target_os = "macos"))]
                let cli_cmd = item
                    .cli_command
                    .as_deref()
                    .or(item.target_path.as_deref())
                    .ok_or_else(|| format!("Не найдена команда для {}", item.name))?;
                spawn_proxied_terminal(&item.id, &item.name, Some(cli_cmd), port, &profile.name, &envs)?;
                None
            }
            LaunchKind::AiTerminal => {
                spawn_proxied_terminal(&item.id, &item.name, None, port, &profile.name, &envs)?;
                None
            }
        };

        let gateway = {
            let mut guard = self.inner.lock().await;
            // macOS open and terminal launchers can exit before their windows close.
            if let Some(child) = process {
                guard.launched_apps.entry(item.id.clone()).or_default().push(child);
            }
            guard.snapshot()
        };

        let mut message = format!("{} запущен через прокси ({})", item.name, profile.name);
        if cfg!(target_os = "macos") && (matches!(item.launch_kind, LaunchKind::CliAgent | LaunchKind::AiTerminal) || matches!(item.launch_kind, LaunchKind::EnvGuiApp)) {
            message = format!("{}: заданы переменные прокси. Программа может их игнорировать.", item.name);
        }
        Ok(LaunchAppResponse::Launched {
            gateway,
            message,
        })
    }
}

fn is_local_port_free(port: u16) -> bool {
    TcpListener::bind(("127.0.0.1", port)).is_ok()
}

fn pick_gateway_port() -> Result<u16, String> {
    for port in 20800..=20820 {
        if is_local_port_free(port) {
            return Ok(port);
        }
    }
    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|e| format!("Не удалось выделить порт для локального шлюза: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("Ошибка чтения порта шлюза: {e}"))?
        .port();
    drop(listener);
    Ok(port)
}

fn build_proxy_env_vars(port: u16) -> Vec<(String, String)> {
    let http_url = format!("http://127.0.0.1:{port}");
    let socks_url = format!("socks5h://127.0.0.1:{port}");
    let no_proxy = "localhost,127.0.0.1,::1,.local,10.0.0.0/8,172.16.0.0/12,192.168.0.0/16".to_string();

    vec![
        ("HTTP_PROXY".into(), http_url.clone()),
        ("HTTPS_PROXY".into(), http_url.clone()),
        ("ALL_PROXY".into(), socks_url.clone()),
        ("http_proxy".into(), http_url.clone()),
        ("https_proxy".into(), http_url.clone()),
        ("all_proxy".into(), socks_url),
        ("NO_PROXY".into(), no_proxy.clone()),
        ("no_proxy".into(), no_proxy),
        ("NODE_USE_ENV_PROXY".into(), "1".into()),
        ("GLOBAL_AGENT_HTTP_PROXY".into(), http_url),
    ]
}

fn is_process_running(proc_name: &str) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut cmd = Command::new("tasklist");
        cmd.args(["/FI", &format!("IMAGENAME eq {proc_name}"), "/NH"])
            .creation_flags(CREATE_NO_WINDOW);
        if let Ok(out) = cmd.output() {
            let stdout = String::from_utf8_lossy(&out.stdout).to_ascii_lowercase();
            return stdout.contains(&proc_name.to_ascii_lowercase());
        }
        false
    }

    #[cfg(target_os = "macos")]
    {
        Command::new("pgrep")
            .args(["-xi", proc_name])
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }

    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = proc_name;
        false
    }
}

async fn terminate_process_gracefully(proc_name: &str) {
    let lower = proc_name.to_ascii_lowercase();
    if lower.contains("ibr-proxy") || lower.contains("sing-box") {
        return;
    }

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = Command::new("taskkill")
            .args(["/IM", proc_name])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
        sleep(Duration::from_millis(700)).await;
        if is_process_running(proc_name) {
            let _ = Command::new("taskkill")
                .args(["/F", "/IM", proc_name])
                .creation_flags(CREATE_NO_WINDOW)
                .output();
            sleep(Duration::from_millis(700)).await;
        }
    }

    #[cfg(target_os = "macos")]
    {
        let _ = Command::new("killall").arg(proc_name).output();
        sleep(Duration::from_millis(800)).await;
    }
}

#[cfg(target_os = "macos")]
fn is_electron_bundle(target: &str) -> bool {
    let contents = std::path::Path::new(target).join("Contents");
    // Some builds rename Electron Framework but still ship the app archive.
    contents.join("Resources/app.asar").is_file()
        || contents.join("Frameworks/Electron Framework.framework").is_dir()
}

#[cfg(target_os = "macos")]
fn run_macos_open(cmd: &mut Command) -> Result<(), String> {
    let output = cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .output()
        .map_err(|e| format!("Не удалось запустить приложение на macOS: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "macOS не открыла приложение ({}): {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(())
}

fn spawn_gui_app(
    target: &str,
    port: u16,
    chromium_flags: bool,
    envs: &[(String, String)],
) -> Result<Option<Child>, String> {
    let proxy_arg = format!("--proxy-server=socks5://127.0.0.1:{port}");
    let bypass_arg =
        "--proxy-bypass-list=<-loopback>;localhost;127.0.0.1;*.local;10.0.0.0/8;172.16.0.0/12;192.168.0.0/16";

    #[cfg(any(windows, target_os = "linux"))]
    {
        let mut cmd = Command::new(target);
        if chromium_flags {
            cmd.arg(&proxy_arg).arg(bypass_arg);
        }
        for (k, v) in envs {
            cmd.env(k, v);
        }
        cmd.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map(Some)
            .map_err(|e| format!("Не удалось запустить приложение: {e}"))
    }

    #[cfg(target_os = "macos")]
    {
        let mut cmd = Command::new("open");
        cmd.arg("-n").arg("-a").arg(target);
        for (k, v) in envs {
            cmd.arg("--env").arg(format!("{k}={v}"));
        }
        if chromium_flags || is_electron_bundle(target) {
            cmd.arg("--args").arg(&proxy_arg).arg(bypass_arg);
        }
        run_macos_open(&mut cmd).map(|_| None)
    }

    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    {
        let _ = (target, port, chromium_flags, envs, proxy_arg, bypass_arg);
        Err("Запуск приложений поддерживается только на Windows и macOS.".into())
    }
}

/// `--proxy-server` does not cover UDP, so WebRTC would reveal the real IP through STUN.
/// Chrome obeys the policy switch. Edge applies it only from the second page of each tab,
/// so there a bundled extension removes WebRTC from pages altogether.
fn webrtc_guard_args(target: &str, data_dir: &std::path::Path) -> std::io::Result<Vec<String>> {
    let mut args = vec!["--webrtc-ip-handling-policy=disable_non_proxied_udp".to_string()];
    let name = target.to_ascii_lowercase();
    if name.contains("msedge") || name.contains("microsoft edge") {
        let dir = data_dir.join("webrtc-guard");
        std::fs::create_dir_all(&dir)?;
        std::fs::write(dir.join("manifest.json"), include_str!("../webrtc-guard/manifest.json"))?;
        std::fs::write(dir.join("block.js"), include_str!("../webrtc-guard/block.js"))?;
        args.push(format!("--load-extension={}", dir.to_string_lossy()));
    }
    Ok(args)
}

fn spawn_isolated_browser(
    target: &str,
    port: u16,
    envs: &[(String, String)],
) -> Result<Option<Child>, String> {
    let profile_dir = BaseDirs::new()
        .map(|b| b.data_local_dir().join("su.increase.ibr-proxy").join("ai-browser-profile"))
        .unwrap_or_else(|| std::env::temp_dir().join("ibr-proxy-ai-browser"));
    let _ = std::fs::create_dir_all(&profile_dir);
    let webrtc_args = webrtc_guard_args(target, profile_dir.parent().unwrap_or(&profile_dir))
        .map_err(|e| format!("Не удалось защитить AI Браузер от утечки WebRTC: {e}"))?;

    let user_data_arg = format!("--user-data-dir={}", profile_dir.to_string_lossy());
    let proxy_arg = format!("--proxy-server=socks5://127.0.0.1:{port}");
    let bypass_arg =
        "--proxy-bypass-list=<-loopback>;localhost;127.0.0.1;*.local;10.0.0.0/8;172.16.0.0/12;192.168.0.0/16";

    #[cfg(windows)]
    {
        let mut cmd = Command::new(target);
        cmd.args([
            user_data_arg.as_str(),
            proxy_arg.as_str(),
            bypass_arg,
            "--no-first-run",
            "--no-default-browser-check",
        ])
        .args(&webrtc_args);
        for (k, v) in envs {
            cmd.env(k, v);
        }
        cmd.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map(Some)
            .map_err(|e| format!("Не удалось открыть AI Браузер: {e}"))
    }

    #[cfg(target_os = "macos")]
    {
        let mut cmd = Command::new("open");
        cmd.arg("-n").arg("-a").arg(target);
        for (k, v) in envs {
            cmd.arg("--env").arg(format!("{k}={v}"));
        }
        cmd.args([
            "--args",
            user_data_arg.as_str(),
            proxy_arg.as_str(),
            bypass_arg,
            "--no-first-run",
            "--no-default-browser-check",
        ])
        .args(&webrtc_args);
        run_macos_open(&mut cmd).map(|_| None)
    }

    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = (target, port, envs, user_data_arg, proxy_arg, bypass_arg, webrtc_args);
        Err("Запуск AI Браузера поддерживается только на Windows и macOS.".into())
    }
}

fn spawn_proxied_terminal(
    app_id: &str,
    app_name: &str,
    cli_cmd: Option<&str>,
    port: u16,
    profile_name: &str,
    envs: &[(String, String)],
) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = app_id;
        let safe_title = format!("IBR Proxy - {}", app_name).replace('\'', "''");
        let safe_profile = profile_name.replace('\'', "''");
        let mut ps_boot = format!(
            "$Host.UI.RawUI.WindowTitle = '{safe_title}'; Set-Location $HOME; Write-Host '[IBR Proxy] Индивидуальный прокси активен (127.0.0.1:{port} - {safe_profile})' -ForegroundColor Magenta; Write-Host ''"
        );
        if let Some(cli) = cli_cmd {
            let safe_cli = cli.replace('\'', "''");
            ps_boot.push_str(&format!("; & '{safe_cli}'"));
        }

        // Prefer Windows Terminal if installed, fallback to native PowerShell console
        let wt_candidate = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .map(|p| p.join("Microsoft").join("WindowsApps").join("wt.exe"));

        if let Some(wt_path) = wt_candidate.filter(|p| p.is_file()) {
            let mut wt_cmd = Command::new(&wt_path);
            wt_cmd.args([
                "new-tab",
                "--title",
                &format!("IBR Proxy - {app_name}"),
                "powershell.exe",
                "-NoLogo",
                "-NoExit",
                "-Command",
                &ps_boot,
            ]);
            for (k, v) in envs {
                wt_cmd.env(k, v);
            }
            if wt_cmd.spawn().is_ok() {
                return Ok(());
            }
        }

        let mut ps_cmd = Command::new("powershell.exe");
        ps_cmd
            .args(["-NoLogo", "-NoExit", "-Command", &ps_boot])
            .creation_flags(CREATE_NEW_CONSOLE);
        for (k, v) in envs {
            ps_cmd.env(k, v);
        }
        ps_cmd
            .spawn()
            .map_err(|e| format!("Не удалось открыть терминал: {e}"))?;
        Ok(())
    }

    #[cfg(target_os = "macos")]
    {
        use std::os::unix::fs::PermissionsExt;
        let script_path = std::env::temp_dir().join(format!("ibr-proxy-{app_id}-{}.command", uuid::Uuid::new_v4()));
        let mut lines = vec![
            "#!/usr/bin/env bash".to_string(),
            "rm -f -- \"$0\"".to_string(),
            "export PATH=\"/opt/homebrew/bin:/usr/local/bin:$HOME/.local/bin:$HOME/.claude/local:$HOME/.npm-global/bin:$HOME/.bun/bin:$PATH\"".to_string(),
        ];
        for (k, v) in envs {
            lines.push(format!("export {k}=\"{v}\""));
        }
        lines.push("cd \"$HOME\"".to_string());
        lines.push(format!(
            "printf '\\033[38;2;232;15;82m[IBR Proxy]\\033[0m Индивидуальный прокси активен (127.0.0.1:{port} - {})\\n\\n'",
            profile_name.replace('\'', "")
        ));
        if let Some(cli) = cli_cmd {
            let quote = |value: &str| format!("'{}'", value.replace('\'', "'\\''"));
            if let Some(dir) = std::path::Path::new(cli).parent().and_then(|d| d.to_str()) {
                lines.push(format!("export PATH={}:\"$PATH\"", quote(dir)));
            }
            lines.push(quote(cli));
        }
        lines.push("exec \"${SHELL:-/bin/zsh}\" -i".to_string());
        std::fs::write(&script_path, lines.join("\n") + "\n")
            .map_err(|e| format!("Не удалось создать скрипт запуска терминала: {e}"))?;
        let _ = std::fs::set_permissions(&script_path, std::fs::Permissions::from_mode(0o700));

        let term_app = if PathBuf::from("/Applications/iTerm.app").exists() {
            "iTerm"
        } else {
            "Terminal"
        };
        run_macos_open(Command::new("open").args(["-a", term_app]).arg(&script_path))
    }

    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = (app_id, app_name, cli_cmd, port, profile_name, envs);
        Err("Запуск терминала поддерживается только на Windows и macOS.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A real child that stays alive until the test closes its input.
    fn waiting_child() -> Child {
        #[cfg(windows)]
        let mut cmd = Command::new("sort.exe");
        #[cfg(not(windows))]
        let mut cmd = Command::new("cat");
        cmd.stdin(Stdio::piped()).stdout(Stdio::null()).spawn().unwrap()
    }

    #[test]
    fn app_exit_and_relaunch_leave_gateway_and_other_apps_running() {
        let mut gateway = GatewayInner::default();
        gateway.child = Some(waiting_child());
        let mut second_launch = waiting_child();
        second_launch.wait().unwrap();
        gateway.launched_apps.insert("a".into(), vec![waiting_child(), second_launch]);
        gateway.launched_apps.insert("b".into(), vec![waiting_child()]);
        assert_eq!(gateway.snapshot().launched_apps, ["a", "b"]);
        assert_eq!(gateway.launched_apps["a"].len(), 1);

        gateway.launched_apps.get_mut("a").unwrap()[0].wait().unwrap();
        assert_eq!(gateway.snapshot().launched_apps, ["b"]);
        gateway.launched_apps.insert("a".into(), vec![waiting_child()]);
        assert_eq!(gateway.snapshot().launched_apps, ["a", "b"]);

        for child in gateway.launched_apps.values_mut().flatten() {
            child.wait().unwrap();
        }
        let status = gateway.snapshot();
        assert!(status.active);
        assert!(status.launched_apps.is_empty());
    }

    #[test]
    fn webrtc_guard_covers_chrome_and_edge() {
        let dir = std::env::temp_dir().join(format!("ibr-webrtc-{}", uuid::Uuid::new_v4()));
        let policy = "--webrtc-ip-handling-policy=disable_non_proxied_udp";

        let chrome = webrtc_guard_args("/Applications/Google Chrome.app", &dir).unwrap();
        assert_eq!(chrome, [policy]);

        for edge in [r"C:\Edge\Application\msedge.exe", "/Applications/Microsoft Edge.app"] {
            let args = webrtc_guard_args(edge, &dir).unwrap();
            assert_eq!(args[0], policy);
            let extension = std::path::Path::new(args[1].strip_prefix("--load-extension=").unwrap());
            let manifest = std::fs::read(extension.join("manifest.json")).unwrap();
            let manifest: serde_json::Value = serde_json::from_slice(&manifest).unwrap();
            let script = manifest["content_scripts"][0]["js"][0].as_str().unwrap();
            assert!(extension.join(script).is_file());
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
