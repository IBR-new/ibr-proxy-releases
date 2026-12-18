use chrono::Utc;
use ibr_proxy_shared::models::{
    AiServiceStatus, ProfileSecret, ProxyCheckResult, ProxyProfile, ProxyProtocol,
};
use ibr_proxy_shared::singbox_config::build_ephemeral_probe_config;
use reqwest::{Client, Proxy};
use std::collections::HashMap;
use std::net::{IpAddr, TcpListener};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::{sleep, timeout};

const BROWSER_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

struct EphemeralSingBox {
    child: Child,
    config_path: PathBuf,
}

impl Drop for EphemeralSingBox {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_file(&self.config_path);
    }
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
            }
        }
    }
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    candidates.push(manifest_dir.join("binaries").join(bin_name));
    if cfg!(windows) {
        candidates.push(
            manifest_dir
                .join("binaries")
                .join("sing-box-x86_64-pc-windows-msvc.exe"),
        );
    }

    candidates.into_iter().find(|p| p.is_file())
}

fn find_free_local_port() -> Result<u16, String> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|e| format!("Не удалось выделить локальный порт для проверки: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("Не удалось прочитать локальный порт: {e}"))?
        .port();
    drop(listener);
    Ok(port)
}

async fn spawn_ephemeral_singbox(
    singbox_path: &Path,
    profile: &ProxyProfile,
    secret: &ProfileSecret,
) -> Result<(EphemeralSingBox, u16), String> {
    let port = find_free_local_port()?;
    let cfg = build_ephemeral_probe_config(profile, secret, port);
    let config_path = std::env::temp_dir().join(format!("ibr-probe-{}.json", uuid::Uuid::new_v4()));
    let json = serde_json::to_string(&cfg)
        .map_err(|e| format!("Ошибка сборки временного конфига проверки: {e}"))?;
    std::fs::write(&config_path, json)
        .map_err(|e| format!("Не удалось записать временный конфиг проверки: {e}"))?;

    let mut cmd = Command::new(singbox_path);
    cmd.arg("run")
        .arg("-c")
        .arg(&config_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let mut child = cmd.spawn().map_err(|e| {
        let _ = std::fs::remove_file(&config_path);
        format!("Не удалось запустить ядро sing-box для проверки: {e}")
    })?;

    // Wait up to 2.0s for the local mixed port to start accepting connections
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        if let Ok(Some(_)) = child.try_wait() {
            let mut err_buf = String::new();
            if let Some(mut stderr) = child.stderr.take() {
                use std::io::Read;
                let _ = stderr.read_to_string(&mut err_buf);
            }
            let _ = std::fs::remove_file(&config_path);
            return Err(translate_human_error(&err_buf));
        }
        if TcpStream::connect(("127.0.0.1", port)).await.is_ok() {
            break;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            let _ = std::fs::remove_file(&config_path);
            return Err("Ядро sing-box не успело запуститься для проверки прокси".to_string());
        }
        sleep(Duration::from_millis(40)).await;
    }

    Ok((EphemeralSingBox { child, config_path }, port))
}

/// Auto-detects SOCKS5 vs HTTP for bare `ip:port:user:pass` strings without a scheme prefix.
pub async fn detect_bare_protocol(
    host: &str,
    port: u16,
    username: Option<&str>,
    password: Option<&str>,
) -> ProxyProtocol {
    let auth = match (username, password) {
        (Some(u), Some(p)) if !u.is_empty() => format!("{u}:{p}@"),
        (Some(u), None) if !u.is_empty() => format!("{u}@"),
        _ => String::new(),
    };
    let host_fmt = if host.contains(':') {
        format!("[{host}]")
    } else {
        host.to_string()
    };

    let socks_url = format!("socks5h://{auth}{host_fmt}:{port}");
    if quick_probe_url(&socks_url).await {
        return ProxyProtocol::Socks5;
    }

    let http_url = format!("http://{auth}{host_fmt}:{port}");
    if quick_probe_url(&http_url).await {
        return ProxyProtocol::Http;
    }

    ProxyProtocol::Socks5
}

async fn quick_probe_url(proxy_url: &str) -> bool {
    let Ok(proxy) = Proxy::all(proxy_url) else {
        return false;
    };
    let Ok(client) = Client::builder()
        .proxy(proxy)
        .timeout(Duration::from_millis(2500))
        .user_agent(BROWSER_UA)
        .build()
    else {
        return false;
    };
    match client.get("http://cp.cloudflare.com/generate_204").send().await {
        Ok(resp) => resp.status().is_success() || resp.status().as_u16() == 204,
        Err(_) => false,
    }
}

/// Probes whether a SOCKS5 server accepts `UDP ASSOCIATE` (RFC 1928 / RFC 1929).
async fn probe_socks5_udp_support(
    host: &str,
    port: u16,
    username: Option<&str>,
    password: Option<&str>,
) -> bool {
    let fut = async {
        let mut stream = TcpStream::connect((host, port)).await.ok()?;
        let has_auth = username.map(|u| !u.is_empty()).unwrap_or(false);
        if has_auth {
            stream.write_all(&[0x05, 0x02, 0x00, 0x02]).await.ok()?;
        } else {
            stream.write_all(&[0x05, 0x01, 0x00]).await.ok()?;
        }

        let mut greeting_resp = [0u8; 2];
        stream.read_exact(&mut greeting_resp).await.ok()?;
        if greeting_resp[0] != 0x05 {
            return Some(false);
        }

        if greeting_resp[1] == 0x02 {
            let u = username.unwrap_or("").as_bytes();
            let p = password.unwrap_or("").as_bytes();
            if u.len() > 255 || p.len() > 255 {
                return Some(false);
            }
            let mut auth_req = Vec::with_capacity(3 + u.len() + p.len());
            auth_req.push(0x01);
            auth_req.push(u.len() as u8);
            auth_req.extend_from_slice(u);
            auth_req.push(p.len() as u8);
            auth_req.extend_from_slice(p);
            stream.write_all(&auth_req).await.ok()?;

            let mut auth_resp = [0u8; 2];
            stream.read_exact(&mut auth_resp).await.ok()?;
            if auth_resp[1] != 0x00 {
                return Some(false);
            }
        } else if greeting_resp[1] != 0x00 {
            return Some(false);
        }

        // SOCKS5 UDP ASSOCIATE: VER=5, CMD=3 (UDP ASSOCIATE), RSV=0, ATYP=1 (IPv4), 0.0.0.0:0
        stream
            .write_all(&[0x05, 0x03, 0x00, 0x01, 0, 0, 0, 0, 0, 0])
            .await
            .ok()?;

        let mut udp_resp = [0u8; 4];
        stream.read_exact(&mut udp_resp).await.ok()?;
        Some(udp_resp[0] == 0x05 && udp_resp[1] == 0x00)
    };

    timeout(Duration::from_millis(1800), fut)
        .await
        .ok()
        .flatten()
        .unwrap_or(false)
}

#[derive(Debug, Default)]
struct TraceInfo {
    ip: Option<String>,
    country_code: Option<String>,
}

fn parse_cf_trace(body: &str) -> TraceInfo {
    let mut map = HashMap::new();
    for line in body.lines() {
        if let Some((k, v)) = line.split_once('=') {
            map.insert(k.trim(), v.trim());
        }
    }
    TraceInfo {
        ip: map.get("ip").map(|s| (*s).to_string()),
        country_code: map
            .get("loc")
            .map(|s| s.to_ascii_uppercase())
            .filter(|s| s.len() == 2 && s != "XX"),
    }
}

async fn fetch_trace(client: &Client) -> Result<(TraceInfo, u64), String> {
    let started = Instant::now();
    let resp = client
        .get("https://1.1.1.1/cdn-cgi/trace")
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let status = resp.status();
    if status.as_u16() == 407 {
        return Err("407 Proxy Authentication Required".to_string());
    }
    if !status.is_success() {
        return Err(format!("HTTP {status}"));
    }
    let body = resp.text().await.map_err(|e| e.to_string())?;
    let latency = started.elapsed().as_millis() as u64;
    Ok((parse_cf_trace(&body), latency))
}

async fn check_ipv4_reachable(client: &Client) -> bool {
    match client.get("https://api4.ipify.org").send().await {
        Ok(resp) => resp.status().is_success(),
        Err(_) => false,
    }
}

async fn check_ai_endpoint(client: &Client, url: &str, geo_markers: &[&str]) -> AiServiceStatus {
    let resp = match client.get(url).send().await {
        Ok(r) => r,
        Err(_) => return AiServiceStatus::Unreachable,
    };
    let final_url = resp.url().as_str().to_ascii_lowercase();
    let status = resp.status().as_u16();

    // Check redirect URLs for region blocks (e.g. Gemini FAQ redirect)
    if final_url.contains("unsupported") || final_url.contains("app-unavailable") {
        return AiServiceStatus::GeoBlocked;
    }

    let body = resp.text().await.unwrap_or_default().to_ascii_lowercase();
    for marker in geo_markers {
        if body.contains(marker) {
            return AiServiceStatus::GeoBlocked;
        }
    }

    // Any HTTP response without geo-block marker (including Cloudflare 403 JS challenge on headless GET)
    // confirms region routing reached the AI service cleanly.
    if (200..500).contains(&status) {
        AiServiceStatus::Ok
    } else {
        AiServiceStatus::Unreachable
    }
}

pub fn mask_ip(ip: &str) -> String {
    if let Ok(addr) = ip.parse::<IpAddr>() {
        match addr {
            IpAddr::V4(v4) => {
                let o = v4.octets();
                format!("{}.{}.*.*", o[0], o[1])
            }
            IpAddr::V6(v6) => {
                let s = v6.segments();
                format!("{:x}:{:x}:*:*", s[0], s[1])
            }
        }
    } else {
        ip.to_string()
    }
}

pub fn country_name_ru(code: &str) -> String {
    match code.to_ascii_uppercase().as_str() {
        "RU" => "Россия",
        "BY" => "Беларусь",
        "NL" => "Нидерланды",
        "DE" => "Германия",
        "US" => "США",
        "GB" | "UK" => "Великобритания",
        "FI" => "Финляндия",
        "FR" => "Франция",
        "SE" => "Швеция",
        "PL" => "Польша",
        "CZ" => "Чехия",
        "AT" => "Австрия",
        "CH" => "Швейцария",
        "ES" => "Испания",
        "IT" => "Италия",
        "EE" => "Эстония",
        "LV" => "Латвия",
        "LT" => "Литва",
        "KZ" => "Казахстан",
        "TR" => "Турция",
        "SG" => "Сингапур",
        "JP" => "Япония",
        "CA" => "Канада",
        "UA" => "Украина",
        "IE" => "Ирландия",
        "NO" => "Норвегия",
        other => return other.to_string(),
    }
    .to_string()
}

pub fn translate_human_error(raw: &str) -> String {
    let lower = raw.to_ascii_lowercase();
    if lower.contains("407")
        || lower.contains("authentication")
        || lower.contains("auth failed")
        || lower.contains("username/password")
        || lower.contains("invalid credentials")
    {
        return "Неверный логин или пароль от прокси. Проверьте данные в личном кабинете, где покупали прокси.".to_string();
    }
    if lower.contains("timed out") || lower.contains("timeout") {
        return "Сервер прокси не отвечает (таймаут). Возможно, истёк срок аренды, неверный порт или ваш провайдер блокирует этот IP.".to_string();
    }
    if lower.contains("refused") || lower.contains("actively refused") || lower.contains("connection reset") {
        return "Сервер прокси отклонил подключение. Проверьте адрес, порт и выбранный протокол (SOCKS5 / HTTP).".to_string();
    }
    if lower.contains("dns") || lower.contains("no such host") || lower.contains("lookup") {
        return "Не удалось найти адрес сервера прокси. Проверьте правильность хоста (IP или домена).".to_string();
    }
    format!("Не удалось подключиться к прокси. Проверьте параметры профиля ({}).", raw.chars().take(120).collect::<String>())
}

fn build_direct_client() -> Result<Client, String> {
    Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(6))
        .user_agent(BROWSER_UA)
        .build()
        .map_err(|e| format!("Ошибка создания HTTP-клиента: {e}"))
}

fn build_direct_reqwest_proxy_client(
    profile: &ProxyProfile,
    secret: &ProfileSecret,
) -> Result<Client, String> {
    let scheme = match profile.protocol {
        ProxyProtocol::Socks5 => "socks5h",
        ProxyProtocol::Http => "http",
        ProxyProtocol::Https => "https",
        _ => {
            return Err("Для проверки VLESS/Shadowsocks/Trojan требуется бинарник sing-box".to_string());
        }
    };
    let host_fmt = if profile.host.contains(':') {
        format!("[{}]", profile.host)
    } else {
        profile.host.clone()
    };
    let base_url = format!("{scheme}://{host_fmt}:{}", profile.port);
    let mut proxy = Proxy::all(&base_url).map_err(|e| format!("Некорректный адрес прокси: {e}"))?;
    if let Some(user) = &profile.username {
        if !user.is_empty() {
            proxy = proxy.basic_auth(user, secret.password.as_deref().unwrap_or(""));
        }
    }
    Client::builder()
        .proxy(proxy)
        .timeout(Duration::from_secs(6))
        .user_agent(BROWSER_UA)
        .build()
        .map_err(|e| format!("Ошибка инициализации прокси-клиента: {e}"))
}

pub async fn check_proxy(profile: &ProxyProfile, secret: &ProfileSecret) -> ProxyCheckResult {
    let checked_at = Utc::now().to_rfc3339();
    let direct_client = match build_direct_client() {
        Ok(c) => c,
        Err(e) => {
            return ProxyCheckResult {
                checked_at,
                direct_ip_masked: None,
                direct_country_code: None,
                direct_country_name: None,
                proxy_reachable: false,
                latency_ms: None,
                exit_ip_masked: None,
                exit_country_code: None,
                exit_country_name: None,
                udp_supported: profile.protocol.supports_udp_by_default(),
                is_ipv6_only: false,
                ai_claude: AiServiceStatus::Unknown,
                ai_chatgpt: AiServiceStatus::Unknown,
                ai_gemini: AiServiceStatus::Unknown,
                warnings: Vec::new(),
                human_error: Some(e),
            };
        }
    };

    // Start direct IP check immediately
    let direct_fut = fetch_trace(&direct_client);

    // Prepare proxy client (prefer ephemeral sing-box so all 6 protocols share exact engine;
    // fallback to direct reqwest::Proxy for HTTP/SOCKS5 if sing-box binary is unavailable).
    let mut _singbox_guard: Option<EphemeralSingBox> = None;
    let proxy_client_res: Result<Client, String> = match resolve_singbox_binary() {
        Some(sb_path) => match spawn_ephemeral_singbox(&sb_path, profile, secret).await {
            Ok((guard, port)) => {
                _singbox_guard = Some(guard);
                let local_url = format!("socks5h://127.0.0.1:{port}");
                Proxy::all(&local_url)
                    .map_err(|e| e.to_string())
                    .and_then(|p| {
                        Client::builder()
                            .proxy(p)
                            .timeout(Duration::from_secs(6))
                            .user_agent(BROWSER_UA)
                            .build()
                            .map_err(|e| e.to_string())
                    })
            }
            Err(e) => Err(e),
        },
        None => build_direct_reqwest_proxy_client(profile, secret),
    };

    let direct_res = direct_fut.await;
    let (direct_ip_masked, direct_country_code, direct_country_name) = match direct_res {
        Ok((info, _)) => {
            let code = info.country_code.clone();
            let name = code.as_deref().map(country_name_ru);
            (info.ip.as_deref().map(mask_ip), code, name)
        }
        Err(_) => (None, None, None),
    };

    let proxy_client = match proxy_client_res {
        Ok(c) => c,
        Err(err_msg) => {
            return ProxyCheckResult {
                checked_at,
                direct_ip_masked,
                direct_country_code,
                direct_country_name,
                proxy_reachable: false,
                latency_ms: None,
                exit_ip_masked: None,
                exit_country_code: None,
                exit_country_name: None,
                udp_supported: false,
                is_ipv6_only: false,
                ai_claude: AiServiceStatus::Unknown,
                ai_chatgpt: AiServiceStatus::Unknown,
                ai_gemini: AiServiceStatus::Unknown,
                warnings: Vec::new(),
                human_error: Some(err_msg),
            };
        }
    };

    // Determine UDP capability
    let udp_fut = async {
        match profile.protocol {
            ProxyProtocol::Vless | ProxyProtocol::Shadowsocks | ProxyProtocol::Trojan => true,
            ProxyProtocol::Http | ProxyProtocol::Https => false,
            ProxyProtocol::Socks5 => {
                probe_socks5_udp_support(
                    &profile.host,
                    profile.port,
                    profile.username.as_deref(),
                    secret.password.as_deref(),
                )
                .await
            }
        }
    };

    let (trace_res, udp_supported) = tokio::join!(fetch_trace(&proxy_client), udp_fut);

    let (proxy_info, latency_ms) = match trace_res {
        Ok(ok) => ok,
        Err(err_raw) => {
            return ProxyCheckResult {
                checked_at,
                direct_ip_masked,
                direct_country_code,
                direct_country_name,
                proxy_reachable: false,
                latency_ms: None,
                exit_ip_masked: None,
                exit_country_code: None,
                exit_country_name: None,
                udp_supported,
                is_ipv6_only: false,
                ai_claude: AiServiceStatus::Unreachable,
                ai_chatgpt: AiServiceStatus::Unreachable,
                ai_gemini: AiServiceStatus::Unreachable,
                warnings: Vec::new(),
                human_error: Some(translate_human_error(&err_raw)),
            };
        }
    };

    let is_ipv6_exit = proxy_info
        .ip
        .as_deref()
        .map(|ip| ip.contains(':'))
        .unwrap_or(false);

    // Parallel AI checks + IPv4 check if exit IP looked like IPv6
    let (ipv4_ok, ai_claude, ai_chatgpt, ai_gemini) = tokio::join!(
        async {
            if is_ipv6_exit {
                check_ipv4_reachable(&proxy_client).await
            } else {
                true
            }
        },
        check_ai_endpoint(
            &proxy_client,
            "https://claude.ai/login",
            &[
                "app unavailable",
                "unavailable in your region",
                "not available in your country",
            ]
        ),
        check_ai_endpoint(
            &proxy_client,
            "https://chatgpt.com/",
            &[
                "unsupported_country",
                "services are not available in your country",
            ]
        ),
        check_ai_endpoint(
            &proxy_client,
            "https://gemini.google.com/app",
            &[
                "gemini isn't currently supported in your country",
                "not available in your country",
            ]
        ),
    );

    let is_ipv6_only = is_ipv6_exit && !ipv4_ok;
    let mut warnings = Vec::new();
    if let Some(code) = proxy_info.country_code.as_deref() {
        if code == "RU" || code == "BY" {
            warnings.push(
                "Этот прокси находится в России/Беларуси — зарубежные нейросети с ним не откроются. Нужен прокси другой страны (например, Нидерланды, Германия или США)."
                    .to_string(),
            );
        }
    }
    if is_ipv6_only {
        warnings.push(
            "Этот прокси поддерживает только IPv6. Большинство программ и нейросетей требуют обычный прокси IPv4."
                .to_string(),
        );
    }

    let exit_country_code = proxy_info.country_code.clone();
    let exit_country_name = exit_country_code.as_deref().map(country_name_ru);
    let exit_ip_masked = proxy_info.ip.as_deref().map(mask_ip);

    ProxyCheckResult {
        checked_at,
        direct_ip_masked,
        direct_country_code,
        direct_country_name,
        proxy_reachable: true,
        latency_ms: Some(latency_ms),
        exit_ip_masked,
        exit_country_code,
        exit_country_name,
        udp_supported,
        is_ipv6_only,
        ai_claude,
        ai_chatgpt,
        ai_gemini,
        warnings,
        human_error: None,
    }
}
