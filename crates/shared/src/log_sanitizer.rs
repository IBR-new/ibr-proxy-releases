use regex::Regex;
use std::sync::OnceLock;

pub fn sanitize_log(input: &str, extra_secrets: &[String]) -> String {
    static URL_CREDS_RE: OnceLock<Regex> = OnceLock::new();
    static URI_SINGLE_SECRET_RE: OnceLock<Regex> = OnceLock::new();
    static JSON_SECRET_RE: OnceLock<Regex> = OnceLock::new();
    static KV_SECRET_RE: OnceLock<Regex> = OnceLock::new();

    let url_creds = URL_CREDS_RE
        .get_or_init(|| Regex::new(r"(?i)(://[^:/\s@]+):([^@\s]+)@").expect("valid regex"));
    let uri_single = URI_SINGLE_SECRET_RE
        .get_or_init(|| Regex::new(r"(?i)(vless|trojan)://([^@\s]+)@").expect("valid regex"));
    let json_secret = JSON_SECRET_RE.get_or_init(|| {
        Regex::new(r#"(?i)("(?:password|uuid|private_key|auth|public_key|pbk)"\s*:\s*")([^"]*)(")"#)
            .expect("valid regex")
    });
    let kv_secret = KV_SECRET_RE.get_or_init(|| {
        Regex::new(r"(?i)\b(password|passwd|uuid|private_key|pbk)=([^\s&;,]+)")
            .expect("valid regex")
    });

    let mut out = url_creds.replace_all(input, "$1:***@").into_owned();
    out = uri_single.replace_all(&out, "$1://***@").into_owned();
    out = json_secret.replace_all(&out, "$1***$3").into_owned();
    out = kv_secret.replace_all(&out, "$1=***").into_owned();

    for secret in extra_secrets {
        if secret.len() >= 3 {
            out = out.replace(secret, "***");
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_url_json_and_vless_secrets() {
        let raw = r#"Connecting via socks5://alice:MyPass123@1.2.3.4:1080 and vless://550e8400-e29b-41d4-a716-446655440000@host:443?pbk=SECRET_PBK_VAL&sni=example.com with {"password":"hidden","uuid":"abc-123"}"#;
        let clean = sanitize_log(raw, &["ExtraSecretToken".to_string()]);
        assert!(!clean.contains("MyPass123"));
        assert!(!clean.contains("550e8400-e29b-41d4-a716-446655440000"));
        assert!(!clean.contains("SECRET_PBK_VAL"));
        assert!(!clean.contains("hidden"));
        assert!(!clean.contains("abc-123"));
        assert!(clean.contains("socks5://alice:***@1.2.3.4:1080"));
        assert!(clean.contains("vless://***@host:443"));
    }

    #[test]
    fn masks_explicit_extra_secrets() {
        let raw = "Error connecting with token VerySecretPass99 to host";
        let clean = sanitize_log(raw, &["VerySecretPass99".to_string()]);
        assert_eq!(clean, "Error connecting with token *** to host");
    }
}
