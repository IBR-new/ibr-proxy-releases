use serde_json::{json, Map, Value};
use std::collections::BTreeSet;

use crate::ipc::TunnelStartPayload;
use crate::models::{MatchMode, ProfileSecret, ProxyProfile, ProxyProtocol};

/// Builds a sing-box outbound JSON object for any supported ProxyProfile + ProfileSecret.
pub fn build_proxy_outbound(profile: &ProxyProfile, secret: &ProfileSecret) -> Value {
    let mut obj = Map::new();
    obj.insert("tag".to_string(), json!("proxy-out"));
    obj.insert("server".to_string(), json!(profile.host));
    obj.insert("server_port".to_string(), json!(profile.port));

    match profile.protocol {
        ProxyProtocol::Socks5 => {
            obj.insert("type".to_string(), json!("socks"));
            obj.insert("version".to_string(), json!("5"));
            if let Some(u) = &profile.username {
                if !u.is_empty() {
                    obj.insert("username".to_string(), json!(u));
                }
            }
            if let Some(p) = &secret.password {
                if !p.is_empty() {
                    obj.insert("password".to_string(), json!(p));
                }
            }
        }
        ProxyProtocol::Http | ProxyProtocol::Https => {
            obj.insert("type".to_string(), json!("http"));
            if let Some(u) = &profile.username {
                if !u.is_empty() {
                    obj.insert("username".to_string(), json!(u));
                }
            }
            if let Some(p) = &secret.password {
                if !p.is_empty() {
                    obj.insert("password".to_string(), json!(p));
                }
            }
            if profile.protocol == ProxyProtocol::Https {
                obj.insert(
                    "tls".to_string(),
                    json!({
                        "enabled": true,
                        "server_name": profile.host
                    }),
                );
            }
        }
        ProxyProtocol::Vless => {
            obj.insert("type".to_string(), json!("vless"));
            obj.insert(
                "uuid".to_string(),
                json!(secret.uuid.as_deref().unwrap_or("")),
            );
            if let Some(tp) = &profile.transport_params {
                if let Some(flow) = &tp.flow {
                    if !flow.is_empty() {
                        obj.insert("flow".to_string(), json!(flow));
                    }
                }
                if tp.tls_enabled {
                    let mut tls = Map::new();
                    tls.insert("enabled".to_string(), json!(true));
                    let sni = tp.sni.as_deref().unwrap_or(&profile.host);
                    tls.insert("server_name".to_string(), json!(sni));
                    if tp.allow_insecure {
                        tls.insert("insecure".to_string(), json!(true));
                    }
                    if let Some(fp) = &tp.fp {
                        if !fp.is_empty() {
                            tls.insert(
                                "utls".to_string(),
                                json!({
                                    "enabled": true,
                                    "fingerprint": fp
                                }),
                            );
                        }
                    }
                    if let Some(pbk) = &tp.pbk {
                        if !pbk.is_empty() {
                            let mut reality = Map::new();
                            reality.insert("enabled".to_string(), json!(true));
                            reality.insert("public_key".to_string(), json!(pbk));
                            if let Some(sid) = &tp.sid {
                                reality.insert("short_id".to_string(), json!(sid));
                            }
                            tls.insert("reality".to_string(), Value::Object(reality));
                        }
                    }
                    obj.insert("tls".to_string(), Value::Object(tls));
                }
                if let Some(transport) = build_transport(tp) {
                    obj.insert("transport".to_string(), transport);
                }
            }
        }
        ProxyProtocol::Shadowsocks => {
            obj.insert("type".to_string(), json!("shadowsocks"));
            let method = profile
                .transport_params
                .as_ref()
                .and_then(|tp| tp.cipher_method.as_deref())
                .unwrap_or("aes-256-gcm");
            obj.insert("method".to_string(), json!(method));
            obj.insert(
                "password".to_string(),
                json!(secret.password.as_deref().unwrap_or("")),
            );
        }
        ProxyProtocol::Trojan => {
            obj.insert("type".to_string(), json!("trojan"));
            obj.insert(
                "password".to_string(),
                json!(secret.password.as_deref().unwrap_or("")),
            );
            let tp = profile.transport_params.as_ref();
            let tls_enabled = tp.map(|t| t.tls_enabled).unwrap_or(true);
            if tls_enabled {
                let mut tls = Map::new();
                tls.insert("enabled".to_string(), json!(true));
                let sni = tp
                    .and_then(|t| t.sni.as_deref())
                    .unwrap_or(&profile.host);
                tls.insert("server_name".to_string(), json!(sni));
                if tp.map(|t| t.allow_insecure).unwrap_or(false) {
                    tls.insert("insecure".to_string(), json!(true));
                }
                if let Some(fp) = tp.and_then(|t| t.fp.as_deref()) {
                    if !fp.is_empty() {
                        tls.insert(
                            "utls".to_string(),
                            json!({
                                "enabled": true,
                                "fingerprint": fp
                            }),
                        );
                    }
                }
                obj.insert("tls".to_string(), Value::Object(tls));
            }
            if let Some(tp) = tp {
                if let Some(transport) = build_transport(tp) {
                    obj.insert("transport".to_string(), transport);
                }
            }
        }
    }

    Value::Object(obj)
}

fn build_transport(tp: &crate::models::TransportParams) -> Option<Value> {
    match tp.network.as_deref() {
        Some("ws") => {
            let mut tr = Map::new();
            tr.insert("type".to_string(), json!("ws"));
            if let Some(path) = &tp.ws_path {
                tr.insert("path".to_string(), json!(path));
            }
            if let Some(host) = &tp.ws_host {
                tr.insert("headers".to_string(), json!({ "Host": host }));
            }
            Some(Value::Object(tr))
        }
        Some("grpc") => {
            let mut tr = Map::new();
            tr.insert("type".to_string(), json!("grpc"));
            if let Some(svc) = &tp.grpc_service {
                tr.insert("service_name".to_string(), json!(svc));
            }
            Some(Value::Object(tr))
        }
        _ => None,
    }
}

/// Generates a minimal, unprivileged sing-box config with a localhost mixed inbound
/// for 1-click proxy testing across all protocols (including VLESS Reality / SS / Trojan).
pub fn build_ephemeral_probe_config(
    profile: &ProxyProfile,
    secret: &ProfileSecret,
    listen_port: u16,
) -> Value {
    let proxy_out = build_proxy_outbound(profile, secret);
    json!({
        "log": {
            "level": "warn",
            "timestamp": false
        },
        "inbounds": [
            {
                "type": "mixed",
                "tag": "probe-in",
                "listen": "127.0.0.1",
                "listen_port": listen_port
            }
        ],
        "outbounds": [
            proxy_out,
            {
                "type": "direct",
                "tag": "direct"
            }
        ],
        "route": {
            "final": "proxy-out"
        }
    })
}

/// Generates an unprivileged local mixed (HTTP + SOCKS5) gateway config on 127.0.0.1
/// for launching individual vibe-coder apps/CLI tools through the proxy (compatible with any active VPN).
/// Loopback and LAN CIDRs always bypass directly so local dev servers keep working.
pub fn build_local_gateway_config(
    profile: &ProxyProfile,
    secret: &ProfileSecret,
    listen_port: u16,
) -> Value {
    let proxy_out = build_proxy_outbound(profile, secret);
    json!({
        "log": {
            "level": "warn",
            "timestamp": false
        },
        "inbounds": [
            {
                "type": "mixed",
                "tag": "gateway-in",
                "listen": "127.0.0.1",
                "listen_port": listen_port
            }
        ],
        "outbounds": [
            proxy_out,
            {
                "type": "direct",
                "tag": "direct"
            }
        ],
        "route": {
            "rules": [
                {
                    "ip_cidr": [
                        "127.0.0.0/8",
                        "10.0.0.0/8",
                        "172.16.0.0/12",
                        "192.168.0.0/16",
                        "100.64.0.0/10",
                        "169.254.0.0/16",
                        "::1/128",
                        "fe80::/10",
                        "fc00::/7"
                    ],
                    "outbound": "direct"
                }
            ],
            "final": "proxy-out"
        }
    })
}

/// IPv6 address of the TUN interface; without it the OS sends IPv6 around the tunnel.
const TUN_INET6: &str = "fdfe:dcba:9876::1/126";

/// Telegram IPv4 networks, from https://core.telegram.org/resources/cidr.txt
const TELEGRAM_INET4: &[&str] = &[
    "91.105.192.0/23",
    "91.108.4.0/22",
    "91.108.8.0/22",
    "91.108.12.0/22",
    "91.108.16.0/22",
    "91.108.20.0/22",
    "91.108.56.0/22",
    "149.154.160.0/20",
    "185.76.151.0/24",
];

/// Drops IPv6 from the TUN inbound, for systems where IPv6 is disabled and
/// the interface cannot get an IPv6 address. Returns false if there was none.
pub fn strip_tun_ipv6(cfg: &mut Value) -> bool {
    let Some(addresses) = cfg["inbounds"][0]["address"].as_array_mut() else {
        return false;
    };
    let before = addresses.len();
    addresses.retain(|a| !a.as_str().is_some_and(|a| a.contains(':')));
    addresses.len() != before
}

struct ProcessMatchers {
    names: Vec<String>,
    exact_paths: Vec<String>,
    path_regexes: Vec<String>,
}

impl ProcessMatchers {
    fn from_payload(payload: &TunnelStartPayload) -> Self {
        let mut names = BTreeSet::new();
        let mut exact_paths = BTreeSet::new();
        let mut path_regexes = BTreeSet::new();

        for app in &payload.selected_apps {
            if !app.exe_path.trim().is_empty() {
                exact_paths.insert(app.exe_path.trim().to_string());
            }
            match app.match_mode {
                MatchMode::DirAndExe => {
                    if !app.process_name.trim().is_empty() {
                        names.insert(app.process_name.trim().to_string());
                    }
                    if let Some(re) = &app.install_dir_regex {
                        if !re.trim().is_empty() {
                            path_regexes.insert(re.trim().to_string());
                        }
                    }
                }
                MatchMode::ExactExe => {
                    // Safety guard: never add generic process_name or folder regex for system-dir executables
                }
            }
        }

        for name in &payload.extra_process_names {
            if !name.trim().is_empty() {
                names.insert(name.trim().to_string());
            }
        }
        for re in &payload.extra_path_regexes {
            if !re.trim().is_empty() {
                path_regexes.insert(re.trim().to_string());
            }
        }

        Self {
            names: names.into_iter().collect(),
            exact_paths: exact_paths.into_iter().collect(),
            path_regexes: path_regexes.into_iter().collect(),
        }
    }

    fn is_empty(&self) -> bool {
        self.names.is_empty() && self.exact_paths.is_empty() && self.path_regexes.is_empty()
    }

    /// Emits an OR-matcher sub-rule list. In sing-box, distinct fields in one rule are ANDed,
    /// so we combine process_name, process_path, and process_path_regex as separate OR branches.
    fn or_subrules(&self) -> Vec<Value> {
        let mut sub = Vec::new();
        if !self.names.is_empty() {
            sub.push(json!({ "process_name": self.names }));
        }
        if !self.exact_paths.is_empty() {
            sub.push(json!({ "process_path": self.exact_paths }));
        }
        if !self.path_regexes.is_empty() {
            sub.push(json!({ "process_path_regex": self.path_regexes }));
        }
        sub
    }

    /// Appends rules that match ANY selected process combined with optional extra conditions
    /// (e.g. `ip_version: 6` or `network: ["udp"]`).
    fn push_rules(&self, out: &mut Vec<Value>, extra_conditions: Option<Map<String, Value>>, action_or_outbound: Map<String, Value>) {
        if self.is_empty() {
            return;
        }
        let or_branches = self.or_subrules();
        if let Some(conds) = extra_conditions {
            // Emit one rule per process matcher branch with the extra condition ANDed to each branch
            for branch in or_branches {
                let mut rule = conds.clone();
                if let Value::Object(bmap) = branch {
                    for (k, v) in bmap {
                        rule.insert(k, v);
                    }
                }
                for (k, v) in &action_or_outbound {
                    rule.insert(k.clone(), v.clone());
                }
                out.push(Value::Object(rule));
            }
        } else if or_branches.len() == 1 {
            let mut rule = match or_branches.into_iter().next().unwrap() {
                Value::Object(m) => m,
                _ => Map::new(),
            };
            for (k, v) in action_or_outbound {
                rule.insert(k, v);
            }
            out.push(Value::Object(rule));
        } else {
            let mut rule = Map::new();
            rule.insert("type".to_string(), json!("logical"));
            rule.insert("mode".to_string(), json!("or"));
            rule.insert("rules".to_string(), Value::Array(or_branches));
            for (k, v) in action_or_outbound {
                rule.insert(k, v);
            }
            out.push(Value::Object(rule));
        }
    }
}

/// Generates a full sing-box v1.14+ TUN + FakeIP + Per-App + Kill-Switch + UDP/QUIC Autopilot config.
pub fn build_tun_config(
    payload: &TunnelStartPayload,
    watchdog_port: u16,
    soft_bypass: bool,
) -> Value {
    let proxy_out = build_proxy_outbound(&payload.profile, &payload.secret);
    let matchers = ProcessMatchers::from_payload(payload);

    let mut route_rules: Vec<Value> = vec![
        // 1. Watchdog health-check port ALWAYS tests proxy-out regardless of process rules
        json!({
            "inbound": ["watchdog-in"],
            "outbound": "proxy-out"
        }),
        // 2. Sniff TLS SNI / HTTP Host / DNS protocol on TUN traffic
        json!({
            "inbound": ["tun-in"],
            "action": "sniff"
        }),
        // 3. Hijack DNS traffic to sing-box FakeIP / Local DNS router
        json!({
            "protocol": "dns",
            "action": "hijack-dns"
        }),
        // 4. Self-avoidance: IBR Proxy binaries never loop back into proxy-out
        json!({
            "process_name": [
                "ibr-proxy.exe",
                "ibr-proxy-service.exe",
                "sing-box.exe",
                "ibr-proxy",
                "ibr-proxy-service",
                "sing-box"
            ],
            "outbound": "direct"
        }),
        // 5. Localhost, LAN, Docker, WSL2, CGNAT, Multicast bypass -> always direct
        json!({
            "ip_cidr": [
                "127.0.0.0/8",
                "10.0.0.0/8",
                "172.16.0.0/12",
                "192.168.0.0/16",
                "100.64.0.0/10",
                "169.254.0.0/16",
                "224.0.0.0/4",
                "255.255.255.255/32",
                "::1/128",
                "fe80::/10",
                "fc00::/7"
            ],
            "outbound": "direct"
        }),
    ];

    // Preserve the Mac's DNS resolver for unselected processes. In particular,
    // never hand fake addresses to applications using the direct route.
    let selective_mac = cfg!(target_os = "macos") && !payload.system_wide;
    if selective_mac {
        route_rules.retain(|r| !matches!(r["action"].as_str(), Some("sniff" | "hijack-dns")));
    }
    let effective_udp = payload.profile.udp_supported
        && !matches!(
            payload.profile.protocol,
            ProxyProtocol::Http | ProxyProtocol::Https
        );

    let route_final = if payload.system_wide {
        // Both rules go before "sniff": sniffing accepts the TCP connection first, so an app
        // would see a dead IPv6 connection as established instead of falling back to IPv4.
        let early_rules = [
            json!({
                "inbound": ["tun-in"],
                "network": ["tcp"],
                "ip_cidr": ["2000::/3"],
                "action": "reject"
            }),
            // Telegram connects to bare IPs with its own protocol: nothing to sniff, and it
            // stays on the proxy even while soft bypass sends other traffic direct.
            json!({
                "inbound": ["tun-in"],
                "network": ["tcp"],
                "ip_cidr": TELEGRAM_INET4,
                "outbound": "proxy-out"
            }),
        ];
        route_rules.splice(1..1, early_rules);

        // System-wide proxy mode: block IPv6 globally on TUN to prevent ISP IPv6 leaks
        route_rules.push(json!({
            "inbound": ["tun-in"],
            "ip_version": 6,
            "action": "reject"
        }));

        // UDP / QUIC Autopilot globally for non-UDP proxies so Chromium/Electron fall back to TCP <10ms
        if !effective_udp && !soft_bypass {
            route_rules.push(json!({
                "inbound": ["tun-in"],
                "network": ["udp"],
                "action": "reject"
            }));
        }

        if soft_bypass && !payload.kill_switch {
            "direct"
        } else {
            "proxy-out"
        }
    } else {
        if !matchers.is_empty() {
            // 6. Block IPv6 for selected apps to prevent real IPv6 ISP leaks
            let mut ipv6_cond = Map::new();
            ipv6_cond.insert("ip_version".to_string(), json!(6));
            let mut reject_action = Map::new();
            reject_action.insert("action".to_string(), json!("reject"));
            matchers.push_rules(&mut route_rules, Some(ipv6_cond), reject_action.clone());

            // 7. UDP / QUIC Autopilot: if proxy lacks UDP (HTTP/HTTPS or SOCKS5 without UDP),
            // reject UDP for selected apps so QUIC/HTTP3 falls back to TCP HTTPS in <10ms and WebRTC cannot leak.
            if !effective_udp && !soft_bypass {
                let mut udp_cond = Map::new();
                udp_cond.insert("network".to_string(), json!(["udp"]));
                matchers.push_rules(&mut route_rules, Some(udp_cond), reject_action);
            }

            // 8. Route selected apps -> proxy-out (strict Kill-Switch: no fallback to direct).
            // Only when user explicitly disabled Kill-Switch AND watchdog detected dead proxy (`soft_bypass`),
            // temporarily route selected apps to direct until watchdog restores proxy-out.
            let target_outbound = if soft_bypass && !payload.kill_switch {
                "direct"
            } else {
                "proxy-out"
            };
            let mut proxy_action = Map::new();
            proxy_action.insert("outbound".to_string(), json!(target_outbound));
            matchers.push_rules(&mut route_rules, None, proxy_action);
        }
        "direct"
    };

    let mut tun_inbound = Map::new();
    tun_inbound.insert("type".to_string(), json!("tun"));
    tun_inbound.insert("tag".to_string(), json!("tun-in"));
    // Windows Wintun allows custom adapter names; macOS XNU strictly requires utun[0-9]* (auto-allocated when omitted).
    if cfg!(windows) {
        tun_inbound.insert("interface_name".to_string(), json!("ibr-tun"));
    }
    tun_inbound.insert("address".to_string(), json!(["172.19.0.1/30"]));
    if selective_mac {
        tun_inbound.insert("dns_mode".into(), json!("disabled"));
    }
    if selective_mac || payload.system_wide {
        tun_inbound.insert("address".into(), json!(["172.19.0.1/30", TUN_INET6]));
    }
    tun_inbound.insert("mtu".to_string(), json!(1400));
    tun_inbound.insert("auto_route".to_string(), json!(true));
    tun_inbound.insert("strict_route".to_string(), json!(false));

    json!({
        "log": {
            "level": "info",
            "timestamp": true
        },
        "dns": {
            "servers": [
                {
                    "tag": "dns-local",
                    "type": "local"
                },
                {
                    "tag": "dns-fakeip",
                    "type": "fakeip",
                    "inet4_range": "198.18.0.0/15"
                }
            ],
            "rules": [
                {
                    "domain": ["localhost"],
                    "domain_suffix": [
                        ".ru",
                        ".xn--p1ai",
                        ".su",
                        ".by",
                        ".local",
                        ".lan",
                        ".internal",
                        ".home",
                        ".localhost"
                    ],
                    "server": "dns-local"
                },
                {
                    "query_type": ["A"],
                    "server": "dns-fakeip"
                }
            ],
            "final": "dns-local",
            "strategy": "ipv4_only"
        },
        "inbounds": [
            Value::Object(tun_inbound),
            {
                "type": "mixed",
                "tag": "watchdog-in",
                "listen": "127.0.0.1",
                "listen_port": watchdog_port
            }
        ],
        "outbounds": [
            proxy_out,
            {
                "type": "direct",
                "tag": "direct"
            }
        ],
        "route": {
            "auto_detect_interface": true,
            "find_process": true,
            "default_domain_resolver": "dns-local",
            "rules": route_rules,
            "final": route_final
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{AppSource, SelectedApp, TransportParams};
    use std::path::PathBuf;
    use std::process::Command;

    fn singbox_binary_path() -> PathBuf {
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        manifest_dir
            .join("..")
            .join("..")
            .join("src-tauri")
            .join("binaries")
            .join(if cfg!(windows) {
                "sing-box.exe"
            } else {
                "sing-box"
            })
    }

    fn run_singbox_check(tag: &str, cfg: &Value) {
        let singbox = singbox_binary_path();
        assert!(
            singbox.exists(),
            "sing-box binary must exist at {:?} (run scripts/fetch-sidecars.ps1)",
            singbox
        );
        let path = std::env::temp_dir().join(format!("ibr-test-{tag}.json"));
        std::fs::write(&path, serde_json::to_string_pretty(cfg).unwrap()).unwrap();

        let output = Command::new(&singbox)
            .arg("check")
            .arg("-c")
            .arg(&path)
            .output()
            .expect("failed to execute sing-box check");
        let _ = std::fs::remove_file(&path);

        assert!(
            output.status.success(),
            "sing-box check failed for {tag}: stdout={} stderr={}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }

    fn sample_profiles() -> Vec<(ProxyProfile, ProfileSecret)> {
        vec![
            (
                ProxyProfile {
                    id: "t-socks5".into(),
                    name: "SOCKS5".into(),
                    protocol: ProxyProtocol::Socks5,
                    host: "198.51.100.1".into(),
                    port: 1080,
                    username: Some("u".into()),
                    has_secret: true,
                    udp_supported: true,
                    transport_params: None,
                    last_check: None,
                },
                ProfileSecret {
                    password: Some("p".into()),
                    ..Default::default()
                },
            ),
            (
                ProxyProfile {
                    id: "t-http".into(),
                    name: "HTTP".into(),
                    protocol: ProxyProtocol::Http,
                    host: "198.51.100.2".into(),
                    port: 8080,
                    username: Some("u".into()),
                    has_secret: true,
                    udp_supported: false,
                    transport_params: None,
                    last_check: None,
                },
                ProfileSecret {
                    password: Some("p".into()),
                    ..Default::default()
                },
            ),
            (
                ProxyProfile {
                    id: "t-vless".into(),
                    name: "VLESS Reality".into(),
                    protocol: ProxyProtocol::Vless,
                    host: "nl.example.com".into(),
                    port: 443,
                    username: None,
                    has_secret: true,
                    udp_supported: true,
                    transport_params: Some(TransportParams {
                        sni: Some("www.microsoft.com".into()),
                        fp: Some("chrome".into()),
                        pbk: Some("jNX_v7eK9p4qR8tU2wX5yZ1aB3cD6eF0gH4iJ7kL8mM".into()),
                        sid: Some("a1b2".into()),
                        flow: Some("xtls-rprx-vision".into()),
                        network: Some("tcp".into()),
                        tls_enabled: true,
                        ..Default::default()
                    }),
                    last_check: None,
                },
                ProfileSecret {
                    uuid: Some("550e8400-e29b-41d4-a716-446655440000".into()),
                    ..Default::default()
                },
            ),
            (
                ProxyProfile {
                    id: "t-ss".into(),
                    name: "Shadowsocks".into(),
                    protocol: ProxyProtocol::Shadowsocks,
                    host: "198.51.100.3".into(),
                    port: 8388,
                    username: None,
                    has_secret: true,
                    udp_supported: true,
                    transport_params: Some(TransportParams {
                        cipher_method: Some("aes-256-gcm".into()),
                        ..Default::default()
                    }),
                    last_check: None,
                },
                ProfileSecret {
                    password: Some("ss-pass-123".into()),
                    ..Default::default()
                },
            ),
            (
                ProxyProfile {
                    id: "t-trojan".into(),
                    name: "Trojan".into(),
                    protocol: ProxyProtocol::Trojan,
                    host: "fi.example.net".into(),
                    port: 443,
                    username: None,
                    has_secret: true,
                    udp_supported: true,
                    transport_params: Some(TransportParams {
                        sni: Some("fi.example.net".into()),
                        tls_enabled: true,
                        ..Default::default()
                    }),
                    last_check: None,
                },
                ProfileSecret {
                    password: Some("trojan-pass".into()),
                    ..Default::default()
                },
            ),
        ]
    }

    #[test]
    fn validates_probe_configs_against_singbox_binary() {
        for (profile, secret) in sample_profiles() {
            let cfg = build_ephemeral_probe_config(&profile, &secret, 54321);
            run_singbox_check(&format!("probe-{}", profile.id), &cfg);
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn mac_selective_tunnel_preserves_default_route_and_dns() {
        let (profile, secret) = sample_profiles().remove(0);
        let pattern = r"^/Applications/ChatGPT\.app/Contents/";
        let payload = TunnelStartPayload {
            profile, secret, system_wide: false, selected_apps: vec![],
            extra_process_names: vec![], extra_path_regexes: vec![pattern.into()], kill_switch: true,
        };
        for bypass in [false, true] {
            let cfg = build_tun_config(&payload, 54325, bypass);
            assert_eq!(cfg["route"]["final"], "direct");
            let rules = cfg["route"]["rules"].as_array().unwrap();
            assert!(rules.iter().all(|r| r["action"] != "hijack-dns"));
            assert!(rules.iter().any(|r| r["process_path_regex"][0] == pattern && r["outbound"] == "proxy-out"));
            assert!(rules.iter().any(|r| r["process_path_regex"][0] == pattern && r["ip_version"] == 6 && r["action"] == "reject"));
            assert_eq!(cfg["inbounds"][0]["address"].as_array().unwrap().len(), 2);
            assert_eq!(cfg["inbounds"][0]["dns_mode"], "disabled");
            run_singbox_check("mac-selective", &cfg);
        }
    }

    #[test]
    fn validates_tun_configs_against_singbox_binary() {
        let selected_apps = vec![
            SelectedApp {
                id: "app-cursor".into(),
                display_name: "Cursor".into(),
                os: "windows".into(),
                exe_path: r"C:\Users\User\AppData\Local\Programs\cursor\Cursor.exe".into(),
                process_name: "Cursor.exe".into(),
                install_dir_regex: Some(r"(?i)^C:\\Users\\User\\AppData\\Local\\Programs\\cursor\\.*$".into()),
                match_mode: MatchMode::DirAndExe,
                source: AppSource::Scanner,
            },
            SelectedApp {
                id: "app-curl".into(),
                display_name: "curl".into(),
                os: "windows".into(),
                exe_path: r"C:\Windows\System32\curl.exe".into(),
                process_name: "curl.exe".into(),
                install_dir_regex: None,
                match_mode: MatchMode::ExactExe,
                source: AppSource::Manual,
            },
        ];

        for (profile, secret) in sample_profiles() {
            let payload = TunnelStartPayload {
                profile: profile.clone(),
                secret,
                system_wide: false,
                selected_apps: selected_apps.clone(),
                extra_process_names: vec!["claude.exe".into(), "node.exe".into()],
                extra_path_regexes: vec![r"(?i)^C:\\Users\\User\\\.gemini\\antigravity\\.*$".into()],
                kill_switch: true,
            };

            let cfg = build_tun_config(&payload, 54322, false);
            run_singbox_check(&format!("tun-{}", profile.id), &cfg);

            // Verify HTTP/non-UDP emits explicit UDP reject rule
            let serialized = serde_json::to_string(&cfg).unwrap();
            if profile.protocol == ProxyProtocol::Http {
                assert!(serialized.contains(r#""network":["udp"]"#));
                assert!(serialized.contains(r#""action":"reject""#));
            }
            // Verify ExactExe curl.exe is NOT in process_name list (only in process_path)
            assert!(serialized.contains(r"C:\\Windows\\System32\\curl.exe"));
            assert!(!serialized.contains(r#""curl.exe""#));
        }
    }

    #[test]
    fn system_wide_captures_ipv6_and_pins_telegram_to_proxy() {
        for (profile, secret) in sample_profiles() {
            let id = profile.id.clone();
            let mut payload = TunnelStartPayload {
                profile, secret, system_wide: true, selected_apps: vec![],
                extra_process_names: vec![], extra_path_regexes: vec![], kill_switch: false,
            };
            for bypass in [false, true] {
                let mut cfg = build_tun_config(&payload, 54326, bypass);
                run_singbox_check(&format!("telegram-{id}-{bypass}"), &cfg);
                let rules = cfg["route"]["rules"].as_array().unwrap();
                let pos = |f: &dyn Fn(&Value) -> bool| rules.iter().position(f).unwrap();
                let sniff = pos(&|r| r["action"] == "sniff");
                assert!(pos(&|r| r["ip_cidr"][0] == "2000::/3" && r["action"] == "reject") < sniff);
                assert!(pos(&|r| r["ip_cidr"] == json!(TELEGRAM_INET4) && r["outbound"] == "proxy-out") < sniff);
                assert_eq!(cfg["inbounds"][0]["address"], json!(["172.19.0.1/30", TUN_INET6]));
                assert!(strip_tun_ipv6(&mut cfg));
                assert_eq!(cfg["inbounds"][0]["address"], json!(["172.19.0.1/30"]));
                assert!(!strip_tun_ipv6(&mut cfg));
                run_singbox_check(&format!("telegram-v4-{id}-{bypass}"), &cfg);
            }
            // Selected-apps mode must not touch Telegram of the rest of the system.
            payload.system_wide = false;
            let cfg = build_tun_config(&payload, 54326, false);
            assert!(!cfg.to_string().contains("149.154.160.0/20"));
        }
    }

    #[test]
    fn validates_system_wide_and_gateway_configs_against_singbox_binary() {
        for (profile, secret) in sample_profiles() {
            let gw_cfg = build_local_gateway_config(&profile, &secret, 20800);
            run_singbox_check(&format!("gw-{}", profile.id), &gw_cfg);

            let payload = TunnelStartPayload {
                profile: profile.clone(),
                secret,
                system_wide: true,
                selected_apps: Vec::new(),
                extra_process_names: Vec::new(),
                extra_path_regexes: Vec::new(),
                kill_switch: true,
            };
            let tun_cfg = build_tun_config(&payload, 54323, false);
            run_singbox_check(&format!("syswide-{}", profile.id), &tun_cfg);

            let serialized = serde_json::to_string(&tun_cfg).unwrap();
            assert!(serialized.contains(r#""final":"proxy-out""#));
            if profile.protocol == ProxyProtocol::Http {
                assert!(serialized.contains(r#""network":["udp"]"#));
            }
        }
    }
}
