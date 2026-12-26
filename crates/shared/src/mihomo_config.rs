//! Config of the mihomo core for the system-wide proxy.
//!
//! The TUN and DNS values repeat what Clash Verge Rev 2.4.7 passes to its core (mihomo 1.19.21):
//! `IClashTemp::template` and `use_tun` there, `DefaultRawConfig` in mihomo.

use serde_json::{json, Map, Value};

use crate::ipc::TunnelStartPayload;
use crate::models::{ProfileSecret, ProxyProfile, ProxyProtocol, TransportParams};

const PROXY: &str = "PROXY";

const DIRECT_NETWORKS: &[&str] = &[
    "127.0.0.0/8",
    "10.0.0.0/8",
    "172.16.0.0/12",
    "192.168.0.0/16",
    "100.64.0.0/10",
    "169.254.0.0/16",
    "224.0.0.0/4",
    "255.255.255.255/32",
];
const DIRECT_NETWORKS6: &[&str] = &["::1/128", "fe80::/10", "fc00::/7", "ff00::/8"];

const OWN_PROCESSES: &[&str] = &[
    "ibr-proxy.exe",
    "ibr-proxy-service.exe",
    "sing-box.exe",
    "ibr-proxy",
    "ibr-proxy-service",
    "sing-box",
];

/// Whether UDP can go through this proxy; otherwise it is rejected, never sent directly.
fn udp_enabled(profile: &ProxyProfile) -> bool {
    profile.udp_supported
        && !matches!(profile.protocol, ProxyProtocol::Http | ProxyProtocol::Https)
}

fn filled(value: &Option<String>) -> Option<&str> {
    value.as_deref().filter(|v| !v.is_empty())
}

fn build_proxy(profile: &ProxyProfile, secret: &ProfileSecret) -> Value {
    let mut p = Map::new();
    p.insert("name".into(), json!(PROXY));
    p.insert("server".into(), json!(profile.host));
    p.insert("port".into(), json!(profile.port));
    let password = secret.password.as_deref().unwrap_or("");
    let default_tp = TransportParams::default();
    let tp = profile.transport_params.as_ref().unwrap_or(&default_tp);

    match profile.protocol {
        ProxyProtocol::Socks5 | ProxyProtocol::Http | ProxyProtocol::Https => {
            let socks = profile.protocol == ProxyProtocol::Socks5;
            p.insert("type".into(), json!(if socks { "socks5" } else { "http" }));
            if let Some(user) = filled(&profile.username) {
                p.insert("username".into(), json!(user));
                p.insert("password".into(), json!(password));
            }
            if profile.protocol == ProxyProtocol::Https {
                p.insert("tls".into(), json!(true));
                p.insert("sni".into(), json!(profile.host));
            }
        }
        ProxyProtocol::Shadowsocks => {
            p.insert("type".into(), json!("ss"));
            p.insert(
                "cipher".into(),
                json!(filled(&tp.cipher_method).unwrap_or("aes-256-gcm")),
            );
            p.insert("password".into(), json!(password));
        }
        ProxyProtocol::Vless => {
            p.insert("type".into(), json!("vless"));
            p.insert("uuid".into(), json!(secret.uuid.as_deref().unwrap_or("")));
            if let Some(flow) = filled(&tp.flow) {
                p.insert("flow".into(), json!(flow));
            }
            if tp.tls_enabled {
                p.insert("tls".into(), json!(true));
                p.insert(
                    "servername".into(),
                    json!(tp.sni.as_deref().unwrap_or(&profile.host)),
                );
                if let Some(pbk) = filled(&tp.pbk) {
                    p.insert(
                        "reality-opts".into(),
                        json!({ "public-key": pbk, "short-id": tp.sid.as_deref().unwrap_or("") }),
                    );
                }
            }
        }
        ProxyProtocol::Trojan => {
            p.insert("type".into(), json!("trojan"));
            p.insert("password".into(), json!(password));
            p.insert(
                "sni".into(),
                json!(tp.sni.as_deref().unwrap_or(&profile.host)),
            );
        }
    }

    if matches!(
        profile.protocol,
        ProxyProtocol::Vless | ProxyProtocol::Trojan
    ) {
        if tp.allow_insecure {
            p.insert("skip-cert-verify".into(), json!(true));
        }
        if let Some(fp) = filled(&tp.fp) {
            p.insert("client-fingerprint".into(), json!(fp));
        }
        match tp.network.as_deref() {
            Some("ws") => {
                let mut ws = Map::new();
                if let Some(path) = &tp.ws_path {
                    ws.insert("path".into(), json!(path));
                }
                if let Some(host) = &tp.ws_host {
                    ws.insert("headers".into(), json!({ "Host": host }));
                }
                p.insert("network".into(), json!("ws"));
                p.insert("ws-opts".into(), Value::Object(ws));
            }
            Some("grpc") => {
                p.insert("network".into(), json!("grpc"));
                p.insert(
                    "grpc-opts".into(),
                    json!({ "grpc-service-name": tp.grpc_service.as_deref().unwrap_or("") }),
                );
            }
            _ => {}
        }
    }
    if udp_enabled(profile) {
        p.insert("udp".into(), json!(true));
    }
    Value::Object(p)
}

/// mihomo can express every profile except trojan without TLS.
pub fn supports(profile: &ProxyProfile) -> bool {
    profile.protocol != ProxyProtocol::Trojan
        || profile
            .transport_params
            .as_ref()
            .map_or(true, |tp| tp.tls_enabled)
}

/// Full config for the system-wide mode. JSON is valid YAML, which mihomo reads.
/// `nameservers` is empty when mihomo can read them from the system itself.
pub fn build_mihomo_config(
    payload: &TunnelStartPayload,
    watchdog_port: u16,
    soft_bypass: bool,
    nameservers: &[String],
) -> Value {
    let bypass = soft_bypass && !payload.kill_switch;

    // The watchdog must always test the proxy itself.
    let mut rules = vec![format!("IN-PORT,{watchdog_port},{PROXY}")];
    rules.extend(
        OWN_PROCESSES
            .iter()
            .map(|name| format!("PROCESS-NAME,{name},DIRECT")),
    );
    rules.extend(
        DIRECT_NETWORKS
            .iter()
            .map(|net| format!("IP-CIDR,{net},DIRECT,no-resolve")),
    );
    rules.extend(
        DIRECT_NETWORKS6
            .iter()
            .map(|net| format!("IP-CIDR6,{net},DIRECT,no-resolve")),
    );
    if bypass {
        rules.push("MATCH,DIRECT".into());
    } else {
        if !udp_enabled(&payload.profile) {
            // Without this rule mihomo sends UDP directly when the proxy cannot carry it.
            rules.push("NETWORK,UDP,REJECT".into());
        }
        rules.push(format!("MATCH,{PROXY}"));
    }

    // Clash defaults to public Chinese resolvers; use the ones of this computer.
    let nameservers = if nameservers.is_empty() {
        json!(["system"])
    } else {
        json!(nameservers)
    };

    let mut config = json!({
        "mode": "rule",
        "log-level": "info",
        "ipv6": true,
        "allow-lan": false,
        "bind-address": "127.0.0.1",
        "mixed-port": watchdog_port,
        "unified-delay": true,
        // Apps keep using the addresses they were given before a restart of the core.
        "profile": { "store-selected": false, "store-fake-ip": true },
        "tun": {
            "enable": true,
            "stack": "gvisor",
            "auto-route": true,
            "strict-route": false,
            "auto-detect-interface": true,
            "dns-hijack": ["any:53"]
        },
        "dns": {
            "enable": true,
            "ipv6": true,
            "enhanced-mode": "fake-ip",
            "fake-ip-range": "198.18.0.1/16",
            "fake-ip-filter": [
                "dns.msftnsci.com",
                "www.msftnsci.com",
                "www.msftconnecttest.com",
                "localhost",
                "+.localhost",
                "+.local",
                "+.lan",
                "+.internal",
                "+.home"
            ],
            "nameserver": nameservers
        },
        "proxies": [build_proxy(&payload.profile, &payload.secret)],
        "rules": rules
    });
    // macOS only accepts utunN names, which mihomo picks itself.
    if !cfg!(target_os = "macos") {
        config["tun"]["device"] = json!("ibr-tun");
    }
    config
}

#[cfg(test)]
mod tests {
    use super::*;

    fn payload(protocol: ProxyProtocol, udp: bool, kill_switch: bool) -> TunnelStartPayload {
        serde_json::from_value(json!({
            "profile": {
                "id": "t", "name": "T", "protocol": protocol, "host": "203.0.113.5",
                "port": 1080, "username": "user", "udp_supported": udp
            },
            "secret": { "password": "p:a#ss" },
            "system_wide": true, "selected_apps": [], "extra_process_names": [],
            "extra_path_regexes": [], "kill_switch": kill_switch
        }))
        .unwrap()
    }

    fn rules(cfg: &Value) -> Vec<&str> {
        cfg["rules"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r.as_str().unwrap())
            .collect()
    }

    #[test]
    fn tun_matches_clash_verge() {
        let cfg = build_mihomo_config(&payload(ProxyProtocol::Socks5, true, true), 5000, false, &[]);
        assert_eq!(cfg["tun"]["stack"], "gvisor");
        assert_eq!(cfg["tun"]["strict-route"], false);
        assert!(cfg["tun"].get("mtu").is_none());
        assert_eq!(cfg["dns"]["enhanced-mode"], "fake-ip");
        assert_eq!(cfg["proxies"][0]["type"], "socks5");
        assert_eq!(cfg["proxies"][0]["password"], "p:a#ss");
        assert_eq!(cfg["proxies"][0]["udp"], true);
        assert_eq!(rules(&cfg).last(), Some(&"MATCH,PROXY"));
    }

    #[test]
    fn udp_never_leaks_past_a_tcp_only_proxy() {
        for p in [
            payload(ProxyProtocol::Socks5, false, true),
            payload(ProxyProtocol::Http, true, true),
        ] {
            let cfg = build_mihomo_config(&p, 5000, false, &[]);
            let rules = rules(&cfg);
            assert_eq!(rules[rules.len() - 2], "NETWORK,UDP,REJECT");
            assert!(cfg["proxies"][0].get("udp").is_none());
        }
    }

    #[test]
    fn soft_bypass_respects_kill_switch_and_keeps_watchdog_on_proxy() {
        let open = build_mihomo_config(&payload(ProxyProtocol::Socks5, true, false), 5000, true, &[]);
        assert_eq!(rules(&open)[0], "IN-PORT,5000,PROXY");
        assert_eq!(rules(&open).last(), Some(&"MATCH,DIRECT"));
        let strict = build_mihomo_config(&payload(ProxyProtocol::Socks5, true, true), 5000, true, &[]);
        assert_eq!(rules(&strict).last(), Some(&"MATCH,PROXY"));
    }
}
