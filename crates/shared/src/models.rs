use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    System,
    Light,
    Dark,
}

impl Default for ThemeMode {
    fn default() -> Self {
        Self::System
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AppSettings {
    #[serde(default)]
    pub theme: ThemeMode,
    #[serde(default)]
    pub autostart: bool,
    #[serde(default)]
    pub start_minimized: bool,
    #[serde(default)]
    pub auto_connect: bool,
    #[serde(default = "default_true")]
    pub kill_switch: bool,
    #[serde(default = "default_true")]
    pub check_updates: bool,
}

fn default_true() -> bool {
    true
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: ThemeMode::System,
            autostart: false,
            start_minimized: false,
            auto_connect: false,
            kill_switch: true,
            check_updates: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ProxyProtocol {
    Socks5,
    Http,
    Https,
    Vless,
    Shadowsocks,
    Trojan,
}

impl ProxyProtocol {
    pub fn display_badge(&self) -> &'static str {
        match self {
            Self::Socks5 => "SOCKS5",
            Self::Http => "HTTP",
            Self::Https => "HTTPS",
            Self::Vless => "VLESS",
            Self::Shadowsocks => "SS",
            Self::Trojan => "Trojan",
        }
    }

    pub fn supports_udp_by_default(&self) -> bool {
        matches!(
            self,
            Self::Vless | Self::Shadowsocks | Self::Trojan | Self::Socks5
        )
    }
}

/// Stored ONLY in OS keyring (Windows DPAPI / Credential Manager or macOS Keychain).
/// Never serialized into `config.json`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProfileSecret {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uuid: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub private_key: Option<String>,
}

impl ProfileSecret {
    pub fn is_empty(&self) -> bool {
        self.password.as_deref().unwrap_or("").is_empty()
            && self.uuid.as_deref().unwrap_or("").is_empty()
            && self.private_key.as_deref().unwrap_or("").is_empty()
    }

    pub fn secret_values(&self) -> Vec<String> {
        let mut out = Vec::new();
        if let Some(p) = &self.password {
            if !p.is_empty() {
                out.push(p.clone());
            }
        }
        if let Some(u) = &self.uuid {
            if !u.is_empty() {
                out.push(u.clone());
            }
        }
        if let Some(k) = &self.private_key {
            if !k.is_empty() {
                out.push(k.clone());
            }
        }
        out
    }
}

/// Non-secret transport parameters for VLESS / Shadowsocks / Trojan.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct TransportParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sni: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fp: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pbk: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sid: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flow: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub network: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ws_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ws_host: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grpc_service: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cipher_method: Option<String>,
    #[serde(default)]
    pub tls_enabled: bool,
    #[serde(default)]
    pub allow_insecure: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AiServiceStatus {
    Ok,
    GeoBlocked,
    Unreachable,
    Unknown,
}

impl Default for AiServiceStatus {
    fn default() -> Self {
        Self::Unknown
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProxyCheckSummary {
    pub checked_at: String,
    pub latency_ms: Option<u64>,
    pub exit_country_code: Option<String>,
    pub exit_country_name: Option<String>,
    pub exit_ip_masked: Option<String>,
    pub ai_claude: AiServiceStatus,
    pub ai_chatgpt: AiServiceStatus,
    pub ai_gemini: AiServiceStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProxyCheckResult {
    pub checked_at: String,
    pub direct_ip_masked: Option<String>,
    pub direct_country_code: Option<String>,
    pub direct_country_name: Option<String>,
    pub proxy_reachable: bool,
    pub latency_ms: Option<u64>,
    pub exit_ip_masked: Option<String>,
    pub exit_country_code: Option<String>,
    pub exit_country_name: Option<String>,
    pub udp_supported: bool,
    pub is_ipv6_only: bool,
    pub ai_claude: AiServiceStatus,
    pub ai_chatgpt: AiServiceStatus,
    pub ai_gemini: AiServiceStatus,
    pub warnings: Vec<String>,
    pub human_error: Option<String>,
}

impl ProxyCheckResult {
    pub fn to_summary(&self) -> ProxyCheckSummary {
        ProxyCheckSummary {
            checked_at: self.checked_at.clone(),
            latency_ms: self.latency_ms,
            exit_country_code: self.exit_country_code.clone(),
            exit_country_name: self.exit_country_name.clone(),
            exit_ip_masked: self.exit_ip_masked.clone(),
            ai_claude: self.ai_claude.clone(),
            ai_chatgpt: self.ai_chatgpt.clone(),
            ai_gemini: self.ai_gemini.clone(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProxyProfile {
    pub id: String,
    pub name: String,
    pub protocol: ProxyProtocol,
    pub host: String,
    pub port: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(default)]
    pub has_secret: bool,
    #[serde(default)]
    pub udp_supported: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transport_params: Option<TransportParams>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_check: Option<ProxyCheckSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MatchMode {
    DirAndExe,
    ExactExe,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AppSource {
    Scanner,
    Manual,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SelectedApp {
    pub id: String,
    pub display_name: String,
    pub os: String,
    pub exe_path: String,
    pub process_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub install_dir_regex: Option<String>,
    pub match_mode: MatchMode,
    pub source: AppSource,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct RoutingConfig {
    #[serde(default)]
    pub enabled_presets: Vec<String>,
    #[serde(default)]
    pub selected_apps: Vec<SelectedApp>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AppConfig {
    pub version: u32,
    #[serde(default)]
    pub settings: AppSettings,
    #[serde(default)]
    pub active_profile_id: Option<String>,
    #[serde(default)]
    pub profiles: Vec<ProxyProfile>,
    #[serde(default)]
    pub routing: RoutingConfig,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            version: 1,
            settings: AppSettings::default(),
            active_profile_id: None,
            profiles: Vec::new(),
            routing: RoutingConfig::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TunnelState {
    ServiceMissing,
    Disconnected,
    Connecting,
    Active,
    Degraded,
    Stopping,
    Error,
}

impl Default for TunnelState {
    fn default() -> Self {
        Self::ServiceMissing
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TunnelStatusPayload {
    pub state: TunnelState,
    pub active_apps_count: usize,
    pub message: Option<String>,
    pub probe_port: Option<u16>,
}

impl Default for TunnelStatusPayload {
    fn default() -> Self {
        Self {
            state: TunnelState::ServiceMissing,
            active_apps_count: 0,
            message: None,
            probe_port: None,
        }
    }
}
