use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD};
use base64::Engine;
use std::collections::HashMap;
use std::net::IpAddr;
use thiserror::Error;
use url::Url;

use crate::models::{ProfileSecret, ProxyProtocol, TransportParams};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedProxy {
    pub name: String,
    pub protocol: ProxyProtocol,
    pub host: String,
    pub port: u16,
    pub username: Option<String>,
    pub secret: ProfileSecret,
    pub transport_params: Option<TransportParams>,
    pub needs_protocol_probe: bool,
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum ProxyParseError {
    #[error("Поле пустое — вставьте строку прокси или ссылку-ключ")]
    EmptyInput,
    #[error("Не удалось распознать формат прокси. Поддерживаются ip:port:login:pass, socks5://, http://, vless://, ss://, trojan://")]
    UnsupportedFormat,
    #[error("Некорректный порт прокси (ожидается число от 1 до 65535)")]
    InvalidPort,
    #[error("Не указан адрес сервера (хост) прокси")]
    MissingHost,
    #[error("В ссылке {0} отсутствуют обязательные учётные данные ({1})")]
    MissingCredentials(&'static str, &'static str),
    #[error("Не удалось декодировать Base64 в ссылке Shadowsocks (ss://)")]
    InvalidBase64,
}

pub fn parse_proxy_input(raw: &str) -> Result<ParsedProxy, ProxyParseError> {
    let cleaned = clean_input(raw);
    if cleaned.is_empty() {
        return Err(ProxyParseError::EmptyInput);
    }

    let lower = cleaned.to_ascii_lowercase();
    if lower.starts_with("vless://") {
        return parse_vless(&cleaned);
    }
    if lower.starts_with("ss://") {
        return parse_shadowsocks(&cleaned);
    }
    if lower.starts_with("trojan://") {
        return parse_trojan(&cleaned);
    }
    if lower.starts_with("socks5://")
        || lower.starts_with("socks5h://")
        || lower.starts_with("socks://")
    {
        return parse_standard_url(&cleaned, ProxyProtocol::Socks5);
    }
    if lower.starts_with("http://") {
        return parse_standard_url(&cleaned, ProxyProtocol::Http);
    }
    if lower.starts_with("https://") {
        return parse_standard_url(&cleaned, ProxyProtocol::Https);
    }

    parse_bare_proxy(&cleaned)
}

fn clean_input(raw: &str) -> String {
    let first_non_empty = raw
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("");
    first_non_empty
        .trim_matches(|c| matches!(c, '"' | '\'' | '`' | ' ' | '\t' | '\r' | '\n'))
        .to_string()
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(h), Some(l)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((h << 4) | l);
                i += 3;
                continue;
            }
        } else if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn decode_base64_flexible(input: &str) -> Result<String, ProxyParseError> {
    let trimmed = input.trim();
    let engines = [&STANDARD, &STANDARD_NO_PAD, &URL_SAFE, &URL_SAFE_NO_PAD];
    for engine in engines {
        if let Ok(bytes) = engine.decode(trimmed) {
            if let Ok(text) = String::from_utf8(bytes) {
                return Ok(text);
            }
        }
    }
    Err(ProxyParseError::InvalidBase64)
}

fn parse_query_map(url: &Url) -> HashMap<String, String> {
    url.query_pairs()
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect()
}

fn non_empty(s: Option<&String>) -> Option<String> {
    s.map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

fn default_profile_name(protocol: &ProxyProtocol, host: &str, tag: Option<&str>) -> String {
    if let Some(t) = tag {
        let decoded = percent_decode(t).trim().to_string();
        if !decoded.is_empty() {
            return decoded;
        }
    }
    format!("{} ({})", protocol.display_badge(), host)
}

fn normalize_host(host: &str) -> Result<String, ProxyParseError> {
    let trimmed = host.trim().trim_start_matches('[').trim_end_matches(']');
    if trimmed.is_empty() || trimmed.contains(char::is_whitespace) {
        return Err(ProxyParseError::MissingHost);
    }
    Ok(trimmed.to_string())
}

fn parse_port(port_str: &str) -> Result<u16, ProxyParseError> {
    let port: u16 = port_str
        .trim()
        .parse()
        .map_err(|_| ProxyParseError::InvalidPort)?;
    if port == 0 {
        return Err(ProxyParseError::InvalidPort);
    }
    Ok(port)
}

fn parse_standard_url(input: &str, protocol: ProxyProtocol) -> Result<ParsedProxy, ProxyParseError> {
    let url = Url::parse(input).map_err(|_| ProxyParseError::UnsupportedFormat)?;
    let host = url
        .host_str()
        .ok_or(ProxyParseError::MissingHost)
        .and_then(normalize_host)?;
    let port = url
        .port_or_known_default()
        .ok_or(ProxyParseError::InvalidPort)?;
    if port == 0 {
        return Err(ProxyParseError::InvalidPort);
    }

    let username = if !url.username().is_empty() {
        Some(percent_decode(url.username()))
    } else {
        None
    };
    let password = url.password().map(percent_decode).filter(|s| !s.is_empty());

    let name = default_profile_name(&protocol, &host, url.fragment());
    Ok(ParsedProxy {
        name,
        protocol,
        host,
        port,
        username,
        secret: ProfileSecret {
            password,
            uuid: None,
            private_key: None,
        },
        transport_params: None,
        needs_protocol_probe: false,
    })
}

fn parse_vless(input: &str) -> Result<ParsedProxy, ProxyParseError> {
    let url = Url::parse(input).map_err(|_| ProxyParseError::UnsupportedFormat)?;
    let uuid = percent_decode(url.username()).trim().to_string();
    if uuid.is_empty() {
        return Err(ProxyParseError::MissingCredentials("vless://", "UUID"));
    }
    let host = url
        .host_str()
        .ok_or(ProxyParseError::MissingHost)
        .and_then(normalize_host)?;
    let port = url.port().ok_or(ProxyParseError::InvalidPort)?;
    if port == 0 {
        return Err(ProxyParseError::InvalidPort);
    }

    let q = parse_query_map(&url);
    let security = q
        .get("security")
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_else(|| "none".to_string());
    let pbk = non_empty(q.get("pbk"));
    let tls_enabled = security == "tls" || security == "reality" || pbk.is_some();
    let allow_insecure = q
        .get("allowInsecure")
        .or_else(|| q.get("insecure"))
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false);

    let params = TransportParams {
        sni: non_empty(q.get("sni")).or_else(|| non_empty(q.get("peer"))),
        fp: non_empty(q.get("fp")),
        pbk,
        sid: non_empty(q.get("sid")),
        flow: non_empty(q.get("flow")),
        network: non_empty(q.get("type")).or_else(|| Some("tcp".to_string())),
        ws_path: non_empty(q.get("path")),
        ws_host: non_empty(q.get("host")),
        grpc_service: non_empty(q.get("serviceName")),
        cipher_method: None,
        tls_enabled,
        allow_insecure,
    };

    let name = default_profile_name(&ProxyProtocol::Vless, &host, url.fragment());
    Ok(ParsedProxy {
        name,
        protocol: ProxyProtocol::Vless,
        host,
        port,
        username: None,
        secret: ProfileSecret {
            password: None,
            uuid: Some(uuid),
            private_key: None,
        },
        transport_params: Some(params),
        needs_protocol_probe: false,
    })
}

fn parse_trojan(input: &str) -> Result<ParsedProxy, ProxyParseError> {
    let url = Url::parse(input).map_err(|_| ProxyParseError::UnsupportedFormat)?;
    let password = percent_decode(url.username()).trim().to_string();
    if password.is_empty() {
        return Err(ProxyParseError::MissingCredentials("trojan://", "пароль"));
    }
    let host = url
        .host_str()
        .ok_or(ProxyParseError::MissingHost)
        .and_then(normalize_host)?;
    let port = url.port().unwrap_or(443);
    if port == 0 {
        return Err(ProxyParseError::InvalidPort);
    }

    let q = parse_query_map(&url);
    let security = q
        .get("security")
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_else(|| "tls".to_string());
    let allow_insecure = q
        .get("allowInsecure")
        .or_else(|| q.get("insecure"))
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false);

    let params = TransportParams {
        sni: non_empty(q.get("sni")).or_else(|| non_empty(q.get("peer"))),
        fp: non_empty(q.get("fp")),
        pbk: None,
        sid: None,
        flow: None,
        network: non_empty(q.get("type")).or_else(|| Some("tcp".to_string())),
        ws_path: non_empty(q.get("path")),
        ws_host: non_empty(q.get("host")),
        grpc_service: non_empty(q.get("serviceName")),
        cipher_method: None,
        tls_enabled: security != "none",
        allow_insecure,
    };

    let name = default_profile_name(&ProxyProtocol::Trojan, &host, url.fragment());
    Ok(ParsedProxy {
        name,
        protocol: ProxyProtocol::Trojan,
        host,
        port,
        username: None,
        secret: ProfileSecret {
            password: Some(password),
            uuid: None,
            private_key: None,
        },
        transport_params: Some(params),
        needs_protocol_probe: false,
    })
}

fn parse_shadowsocks(input: &str) -> Result<ParsedProxy, ProxyParseError> {
    let rest = &input[5..]; // strip "ss://"
    let (without_fragment, fragment) = match rest.split_once('#') {
        Some((main, tag)) => (main, Some(tag)),
        None => (rest, None),
    };
    // Strip optional SIP002 plugin query string
    let main_part = without_fragment
        .split_once('?')
        .map(|(head, _)| head)
        .unwrap_or(without_fragment);

    let (method, password, host, port) = if let Some((userinfo_raw, hostport_raw)) =
        main_part.rsplit_once('@')
    {
        let (host, port) = split_host_port(hostport_raw.trim_end_matches('/'))?;
        let decoded_userinfo = if userinfo_raw.contains(':') {
            percent_decode(userinfo_raw)
        } else {
            decode_base64_flexible(&percent_decode(userinfo_raw))?
        };
        let (method, password) = decoded_userinfo
            .split_once(':')
            .ok_or(ProxyParseError::MissingCredentials(
                "ss://",
                "метод и пароль",
            ))?;
        (method.to_string(), password.to_string(), host, port)
    } else {
        // Legacy format: ss://BASE64(method:password@host:port)
        let decoded = decode_base64_flexible(main_part.trim_end_matches('/'))?;
        let (userinfo, hostport) = decoded
            .rsplit_once('@')
            .ok_or(ProxyParseError::UnsupportedFormat)?;
        let (method, password) = userinfo
            .split_once(':')
            .ok_or(ProxyParseError::MissingCredentials(
                "ss://",
                "метод и пароль",
            ))?;
        let (host, port) = split_host_port(hostport)?;
        (method.to_string(), password.to_string(), host, port)
    };

    if method.trim().is_empty() || password.is_empty() {
        return Err(ProxyParseError::MissingCredentials(
            "ss://",
            "метод шифрования и пароль",
        ));
    }

    let params = TransportParams {
        cipher_method: Some(method.trim().to_string()),
        ..Default::default()
    };

    let name = default_profile_name(&ProxyProtocol::Shadowsocks, &host, fragment);
    Ok(ParsedProxy {
        name,
        protocol: ProxyProtocol::Shadowsocks,
        host,
        port,
        username: None,
        secret: ProfileSecret {
            password: Some(password),
            uuid: None,
            private_key: None,
        },
        transport_params: Some(params),
        needs_protocol_probe: false,
    })
}

fn split_host_port(s: &str) -> Result<(String, u16), ProxyParseError> {
    let trimmed = s.trim();
    if let Some(after_open) = trimmed.strip_prefix('[') {
        let (ip_part, rest) = after_open
            .split_once(']')
            .ok_or(ProxyParseError::UnsupportedFormat)?;
        let port_str = rest
            .strip_prefix(':')
            .ok_or(ProxyParseError::InvalidPort)?;
        let host = normalize_host(ip_part)?;
        let port = parse_port(port_str)?;
        return Ok((host, port));
    }

    let (host_part, port_str) = trimmed
        .rsplit_once(':')
        .ok_or(ProxyParseError::UnsupportedFormat)?;
    let host = normalize_host(host_part)?;
    let port = parse_port(port_str)?;
    Ok((host, port))
}

fn is_likely_host(host: &str) -> bool {
    let h = host.trim().trim_start_matches('[').trim_end_matches(']');
    if h.is_empty() || h.contains(char::is_whitespace) {
        return false;
    }
    if h.parse::<IpAddr>().is_ok() {
        return true;
    }
    if h.eq_ignore_ascii_case("localhost") {
        return true;
    }
    h.contains('.') && !h.starts_with('.') && !h.ends_with('.')
}

fn parse_bare_proxy(input: &str) -> Result<ParsedProxy, ProxyParseError> {
    // 1) Formats with '@': user:pass@host:port OR host:port@user:pass
    if let Some((left, right)) = input.rsplit_once('@') {
        let right_hp = split_host_port(right).ok();
        let left_hp = split_host_port(left).ok();

        let (host, port, creds_part) = match (left_hp, right_hp) {
            (Some((lh, lp)), Some((rh, rp))) => {
                if is_likely_host(&lh) && !is_likely_host(&rh) {
                    (lh, lp, right)
                } else {
                    (rh, rp, left)
                }
            }
            (None, Some((rh, rp))) => (rh, rp, left),
            (Some((lh, lp)), None) => (lh, lp, right),
            (None, None) => return Err(ProxyParseError::UnsupportedFormat),
        };

        let (username, password) = match creds_part.split_once(':') {
            Some((u, p)) => (
                Some(u.to_string()).filter(|s| !s.is_empty()),
                Some(p.to_string()).filter(|s| !s.is_empty()),
            ),
            None => (
                Some(creds_part.to_string()).filter(|s| !s.is_empty()),
                None,
            ),
        };

        return Ok(ParsedProxy {
            name: default_profile_name(&ProxyProtocol::Socks5, &host, None),
            protocol: ProxyProtocol::Socks5,
            host,
            port,
            username,
            secret: ProfileSecret {
                password,
                uuid: None,
                private_key: None,
            },
            transport_params: None,
            needs_protocol_probe: true,
        });
    }

    // 2) Bracketed IPv6 without '@': [2001:db8::1]:8000 or [2001:db8::1]:8000:user:pass
    if let Some(after_open) = input.strip_prefix('[') {
        let (ip_part, rest) = after_open
            .split_once(']')
            .ok_or(ProxyParseError::UnsupportedFormat)?;
        let rest = rest
            .strip_prefix(':')
            .ok_or(ProxyParseError::InvalidPort)?;
        let host = normalize_host(ip_part)?;
        let parts: Vec<&str> = rest.splitn(3, ':').collect();
        let (port, username, password) = match parts.len() {
            1 => (parse_port(parts[0])?, None, None),
            3 => (
                parse_port(parts[0])?,
                Some(parts[1].to_string()).filter(|s| !s.is_empty()),
                Some(parts[2].to_string()).filter(|s| !s.is_empty()),
            ),
            _ => return Err(ProxyParseError::UnsupportedFormat),
        };
        return Ok(ParsedProxy {
            name: default_profile_name(&ProxyProtocol::Socks5, &host, None),
            protocol: ProxyProtocol::Socks5,
            host,
            port,
            username,
            secret: ProfileSecret {
                password,
                uuid: None,
                private_key: None,
            },
            transport_params: None,
            needs_protocol_probe: true,
        });
    }

    // 3) Colon-separated: host:port OR host:port:user:pass (preserves ':' inside password)
    let parts: Vec<&str> = input.splitn(4, ':').collect();
    match parts.len() {
        2 => {
            let host = normalize_host(parts[0])?;
            let port = parse_port(parts[1])?;
            Ok(ParsedProxy {
                name: default_profile_name(&ProxyProtocol::Socks5, &host, None),
                protocol: ProxyProtocol::Socks5,
                host,
                port,
                username: None,
                secret: ProfileSecret::default(),
                transport_params: None,
                needs_protocol_probe: true,
            })
        }
        4 => {
            let host = normalize_host(parts[0])?;
            let port = parse_port(parts[1])?;
            let username = Some(parts[2].to_string()).filter(|s| !s.is_empty());
            let password = Some(parts[3].to_string()).filter(|s| !s.is_empty());
            Ok(ParsedProxy {
                name: default_profile_name(&ProxyProtocol::Socks5, &host, None),
                protocol: ProxyProtocol::Socks5,
                host,
                port,
                username,
                secret: ProfileSecret {
                    password,
                    uuid: None,
                    private_key: None,
                },
                transport_params: None,
                needs_protocol_probe: true,
            })
        }
        _ => Err(ProxyParseError::UnsupportedFormat),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_bare_ip_port_user_pass() {
        let p = parse_proxy_input("  \"185.22.33.44:8000:user123:pass:with:colons\"  ").unwrap();
        assert_eq!(p.protocol, ProxyProtocol::Socks5);
        assert!(p.needs_protocol_probe);
        assert_eq!(p.host, "185.22.33.44");
        assert_eq!(p.port, 8000);
        assert_eq!(p.username.as_deref(), Some("user123"));
        assert_eq!(p.secret.password.as_deref(), Some("pass:with:colons"));
    }

    #[test]
    fn parses_bare_user_pass_at_host_port() {
        let p = parse_proxy_input("myuser:myp%40ss@185.22.33.44:1080").unwrap();
        assert!(p.needs_protocol_probe);
        assert_eq!(p.host, "185.22.33.44");
        assert_eq!(p.port, 1080);
        assert_eq!(p.username.as_deref(), Some("myuser"));
        assert_eq!(p.secret.password.as_deref(), Some("myp%40ss"));
    }

    #[test]
    fn parses_bare_host_port_at_user_pass() {
        let p = parse_proxy_input("185.22.33.44:8080@proxyuser:12345").unwrap();
        assert!(p.needs_protocol_probe);
        assert_eq!(p.host, "185.22.33.44");
        assert_eq!(p.port, 8080);
        assert_eq!(p.username.as_deref(), Some("proxyuser"));
        assert_eq!(p.secret.password.as_deref(), Some("12345"));
    }

    #[test]
    fn parses_bare_host_port_without_auth() {
        let p = parse_proxy_input("proxy.example.com:3128").unwrap();
        assert!(p.needs_protocol_probe);
        assert_eq!(p.host, "proxy.example.com");
        assert_eq!(p.port, 3128);
        assert!(p.username.is_none());
        assert!(p.secret.is_empty());
    }

    #[test]
    fn parses_bare_ipv6_with_auth() {
        let p = parse_proxy_input("[2001:db8::1]:9000:u1:p1").unwrap();
        assert!(p.needs_protocol_probe);
        assert_eq!(p.host, "2001:db8::1");
        assert_eq!(p.port, 9000);
        assert_eq!(p.username.as_deref(), Some("u1"));
        assert_eq!(p.secret.password.as_deref(), Some("p1"));
    }

    #[test]
    fn parses_socks5_url_with_percent_encoded_creds_and_tag() {
        let p = parse_proxy_input("socks5://user%40mail:p%3Ass%21@198.51.100.5:1080#NL%20Fast")
            .unwrap();
        assert_eq!(p.protocol, ProxyProtocol::Socks5);
        assert!(!p.needs_protocol_probe);
        assert_eq!(p.host, "198.51.100.5");
        assert_eq!(p.port, 1080);
        assert_eq!(p.username.as_deref(), Some("user@mail"));
        assert_eq!(p.secret.password.as_deref(), Some("p:ss!"));
        assert_eq!(p.name, "NL Fast");
    }

    #[test]
    fn parses_http_and_https_urls() {
        let p = parse_proxy_input("http://login:secret@203.0.113.10:8080").unwrap();
        assert_eq!(p.protocol, ProxyProtocol::Http);
        assert!(!p.needs_protocol_probe);
        assert_eq!(p.port, 8080);

        let p2 = parse_proxy_input("https://login:secret@secure.proxy.dev:8443").unwrap();
        assert_eq!(p2.protocol, ProxyProtocol::Https);
        assert_eq!(p2.host, "secure.proxy.dev");
        assert_eq!(p2.port, 8443);
    }

    #[test]
    fn parses_vless_reality_link() {
        let uri = "vless://550e8400-e29b-41d4-a716-446655440000@nl.example.com:443?encryption=none&flow=xtls-rprx-vision&security=reality&sni=www.microsoft.com&fp=chrome&pbk=AbCdEf1234567890&sid=a1b2c3&type=tcp#%D0%9D%D0%B8%D0%B4%D0%B5%D1%80%D0%BB%D0%B0%D0%BD%D0%B4%D1%8B";
        let p = parse_proxy_input(uri).unwrap();
        assert_eq!(p.protocol, ProxyProtocol::Vless);
        assert!(!p.needs_protocol_probe);
        assert_eq!(p.name, "Нидерланды");
        assert_eq!(p.host, "nl.example.com");
        assert_eq!(p.port, 443);
        assert_eq!(
            p.secret.uuid.as_deref(),
            Some("550e8400-e29b-41d4-a716-446655440000")
        );
        let tp = p.transport_params.unwrap();
        assert!(tp.tls_enabled);
        assert_eq!(tp.sni.as_deref(), Some("www.microsoft.com"));
        assert_eq!(tp.pbk.as_deref(), Some("AbCdEf1234567890"));
        assert_eq!(tp.sid.as_deref(), Some("a1b2c3"));
        assert_eq!(tp.fp.as_deref(), Some("chrome"));
        assert_eq!(tp.flow.as_deref(), Some("xtls-rprx-vision"));
    }

    #[test]
    fn parses_shadowsocks_sip002_and_legacy() {
        // SIP002: aes-256-gcm:my-ss-pass -> YWVzLTI1Ni1nY206bXktc3MtcGFzcw
        let sip002 = "ss://YWVzLTI1Ni1nY206bXktc3MtcGFzcw@198.51.100.9:8388#DE-Node";
        let p = parse_proxy_input(sip002).unwrap();
        assert_eq!(p.protocol, ProxyProtocol::Shadowsocks);
        assert_eq!(p.host, "198.51.100.9");
        assert_eq!(p.port, 8388);
        assert_eq!(p.secret.password.as_deref(), Some("my-ss-pass"));
        assert_eq!(
            p.transport_params.unwrap().cipher_method.as_deref(),
            Some("aes-256-gcm")
        );
        assert_eq!(p.name, "DE-Node");

        // Legacy: chacha20-ietf-poly1305:secret99@198.51.100.9:8388
        let encoded = STANDARD_NO_PAD.encode("chacha20-ietf-poly1305:secret99@198.51.100.9:8388");
        let legacy = format!("ss://{}#LegacySS", encoded);
        let p2 = parse_proxy_input(&legacy).unwrap();
        assert_eq!(p2.secret.password.as_deref(), Some("secret99"));
        assert_eq!(
            p2.transport_params.unwrap().cipher_method.as_deref(),
            Some("chacha20-ietf-poly1305")
        );
    }

    #[test]
    fn parses_trojan_link() {
        let uri = "trojan://superSecretPass@fi.example.net:443?security=tls&sni=fi.example.net#Finland";
        let p = parse_proxy_input(uri).unwrap();
        assert_eq!(p.protocol, ProxyProtocol::Trojan);
        assert_eq!(p.host, "fi.example.net");
        assert_eq!(p.port, 443);
        assert_eq!(p.secret.password.as_deref(), Some("superSecretPass"));
        assert_eq!(p.name, "Finland");
        assert!(p.transport_params.unwrap().tls_enabled);
    }

    #[test]
    fn rejects_empty_and_invalid_inputs() {
        assert_eq!(parse_proxy_input("   \n  "), Err(ProxyParseError::EmptyInput));
        assert_eq!(
            parse_proxy_input("185.22.33.44:99999:u:p"),
            Err(ProxyParseError::InvalidPort)
        );
        assert_eq!(
            parse_proxy_input("not-a-proxy-string"),
            Err(ProxyParseError::UnsupportedFormat)
        );
    }

    #[test]
    fn extracts_first_non_empty_line_from_multiline_paste() {
        let multiline = "\n\n  socks5://u:p@1.2.3.4:1080  \nвторая строка описания";
        let p = parse_proxy_input(multiline).unwrap();
        assert_eq!(p.host, "1.2.3.4");
        assert_eq!(p.port, 1080);
    }
}
