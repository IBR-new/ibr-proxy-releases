use serde::{Deserialize, Serialize};

use crate::models::{ProfileSecret, ProxyProfile, SelectedApp, TunnelStatusPayload};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TunnelStartPayload {
    pub profile: ProxyProfile,
    pub secret: ProfileSecret,
    #[serde(default)]
    pub system_wide: bool,
    pub selected_apps: Vec<SelectedApp>,
    pub extra_process_names: Vec<String>,
    pub extra_path_regexes: Vec<String>,
    pub kill_switch: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "cmd", content = "payload", rename_all = "snake_case")]
pub enum ServiceRequest {
    Ping,
    GetStatus,
    StartTunnel(TunnelStartPayload),
    ReloadRules(TunnelStartPayload),
    StopTunnel,
    GetLogs { lines: usize },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "status", content = "data", rename_all = "snake_case")]
pub enum ServiceResponse {
    Pong { version: String },
    Status(TunnelStatusPayload),
    Logs(Vec<String>),
    Ok,
    Error { code: String, message: String },
}
