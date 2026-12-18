export type ThemeMode = "system" | "light" | "dark";

export interface AppSettings {
  theme: ThemeMode;
  autostart: boolean;
  start_minimized: boolean;
  auto_connect: boolean;
  kill_switch: boolean;
  check_updates: boolean;
}

export type ProxyProtocol =
  | "socks5"
  | "http"
  | "https"
  | "vless"
  | "shadowsocks"
  | "trojan";

export interface TransportParams {
  sni?: string | null;
  fp?: string | null;
  pbk?: string | null;
  sid?: string | null;
  flow?: string | null;
  network?: string | null;
  ws_path?: string | null;
  ws_host?: string | null;
  grpc_service?: string | null;
  cipher_method?: string | null;
  tls_enabled: boolean;
  allow_insecure: boolean;
}

export type AiServiceStatus = "ok" | "geo_blocked" | "unreachable" | "unknown";

export interface ProxyCheckSummary {
  checked_at: string;
  latency_ms: number | null;
  exit_country_code: string | null;
  exit_country_name: string | null;
  exit_ip_masked: string | null;
  ai_claude: AiServiceStatus;
  ai_chatgpt: AiServiceStatus;
  ai_gemini: AiServiceStatus;
}

export interface ProxyCheckResult {
  checked_at: string;
  direct_ip_masked: string | null;
  direct_country_code: string | null;
  direct_country_name: string | null;
  proxy_reachable: boolean;
  latency_ms: number | null;
  exit_ip_masked: string | null;
  exit_country_code: string | null;
  exit_country_name: string | null;
  udp_supported: boolean;
  is_ipv6_only: boolean;
  ai_claude: AiServiceStatus;
  ai_chatgpt: AiServiceStatus;
  ai_gemini: AiServiceStatus;
  warnings: string[];
  human_error: string | null;
}

export interface ProxyProfile {
  id: string;
  name: string;
  protocol: ProxyProtocol;
  host: string;
  port: number;
  username?: string | null;
  has_secret: boolean;
  udp_supported: boolean;
  transport_params?: TransportParams | null;
  last_check?: ProxyCheckSummary | null;
}

export interface SelectedApp {
  id: string;
  display_name: string;
  os: string;
  exe_path: string;
  process_name: string;
  install_dir_regex?: string | null;
  match_mode: "dir_and_exe" | "exact_exe";
  source: "scanner" | "manual";
}

export interface RoutingConfig {
  enabled_presets: string[];
  selected_apps: SelectedApp[];
}

export interface AppConfig {
  version: number;
  settings: AppSettings;
  active_profile_id: string | null;
  profiles: ProxyProfile[];
  routing: RoutingConfig;
}

export type TunnelState =
  | "service_missing"
  | "disconnected"
  | "connecting"
  | "active"
  | "degraded"
  | "stopping"
  | "error";

export interface TunnelStatusPayload {
  state: TunnelState;
  active_apps_count: number;
  message: string | null;
  probe_port: number | null;
}

export type VibeAppCategory = "ide" | "cli" | "assistant";

export type LaunchKind =
  | "electron_app"
  | "env_gui_app"
  | "cli_agent"
  | "ai_terminal"
  | "isolated_browser";

export interface VibeAppItem {
  id: string;
  name: string;
  subtitle: string;
  category: VibeAppCategory;
  badge: string;
  installed: boolean;
  target_path: string | null;
  cli_command: string | null;
  process_name: string | null;
  icon_data_url: string | null;
  launch_kind: LaunchKind;
}

export interface GatewayStatus {
  active: boolean;
  port: number | null;
  profile_id: string | null;
  launched_apps: string[];
}

export type LaunchAppResponse =
  | {
      outcome: "launched";
      gateway: GatewayStatus;
      message: string;
    }
  | {
      outcome: "already_running";
      app_id: string;
      app_name: string;
      message: string;
    };

export interface BootstrapPayload {
  config: AppConfig;
  tunnel_status: TunnelStatusPayload;
  gateway_status: GatewayStatus;
  singbox_ready: boolean;
  app_version: string;
}

export interface UpdateInfo {
  current_version: string;
  latest_version: string;
  release_url: string;
}

export interface ParsedProxyPreview {
  name: string;
  protocol: ProxyProtocol;
  host: string;
  port: number;
  username: string | null;
  has_secret: boolean;
  needs_protocol_probe: boolean;
  transport_params: TransportParams | null;
}

export interface SaveProfilePayload {
  id?: string | null;
  raw_input?: string | null;
  name?: string | null;
  protocol?: ProxyProtocol | null;
  host?: string | null;
  port?: number | null;
  username?: string | null;
  password_or_uuid?: string | null;
  transport_params?: TransportParams | null;
  auto_probe_protocol?: boolean | null;
}

export interface SaveProfileResponse {
  config: AppConfig;
  saved_profile_id: string;
}
