use std::process::Command;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const CONFLICTING_KEYWORDS: &[&str] = &[
    "wireguard",
    "clash",
    "mihomo",
    "nekoray",
    "v2ray",
    "outline",
    "mullvad",
    "protonvpn",
    "nordlynx",
    "openvpn",
    "amnezia",
    "hiddify",
];

/// Checks whether another third-party TUN/VPN adapter (not `ibr-tun`) appears active with an IPv4 address.
pub fn check_conflicting_vpn() -> Option<String> {
    #[cfg(windows)]
    {
        let mut cmd = Command::new("ipconfig");
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        let Ok(out) = cmd.output() else {
            return None;
        };
        let text = String::from_utf8_lossy(&out.stdout);
        return detect_vpn_in_ipconfig(&text);
    }

    #[cfg(target_os = "macos")]
    {
        let Ok(out) = Command::new("netstat").args(["-rn", "-f", "inet"]).output() else {
            return None;
        };
        let text = String::from_utf8_lossy(&out.stdout);
        for line in text.lines() {
            let cols: Vec<&str> = line.split_whitespace().collect();
            if cols.len() >= 4
                && (cols[0] == "0/1" || cols[0] == "128.0/1" || cols[0] == "default")
                && cols[3].starts_with("utun")
            {
                return Some(format!(
                    "На Mac уже активен другой VPN-туннель ({}). Выключите его, чтобы IBR Proxy мог работать точечно только для выбранных программ.",
                    cols[3]
                ));
            }
        }
        return None;
    }

    #[cfg(not(any(windows, target_os = "macos")))]
    {
        None
    }
}

fn detect_vpn_in_ipconfig(output: &str) -> Option<String> {
    let mut current_adapter: Option<String> = None;
    let mut is_suspicious = false;

    for raw_line in output.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }
        // Adapter headers start at column 0 and end with ':'
        if !raw_line.starts_with(' ') && !raw_line.starts_with('\t') && trimmed.ends_with(':') {
            let lower = trimmed.to_ascii_lowercase();
            current_adapter = Some(trimmed.trim_end_matches(':').to_string());
            is_suspicious = !lower.contains("ibr-tun")
                && CONFLICTING_KEYWORDS.iter().any(|kw| lower.contains(kw));
            continue;
        }

        if is_suspicious {
            let lower = trimmed.to_ascii_lowercase();
            if lower.contains("ipv4") || lower.contains("ip-адрес") || lower.contains("default gateway") || lower.contains("основной шлюз") {
                if let Some((_, val)) = trimmed.split_once(':') {
                    let v = val.trim();
                    if !v.is_empty() && v.chars().any(|c| c.is_ascii_digit()) {
                        let name = current_adapter.unwrap_or_else(|| "VPN".to_string());
                        return Some(format!(
                            "На компьютере уже включён другой VPN ({name}). Выключите его, чтобы IBR Proxy мог работать точечно только для выбранных программ."
                        ));
                    }
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignores_ibr_tun_and_detects_wireguard() {
        let own = "Unknown adapter ibr-tun:\n   IPv4 Address. . . . . . . . . . . : 172.19.0.1\n";
        assert!(detect_vpn_in_ipconfig(own).is_none());

        let wg = "Unknown adapter WireGuard Tunnel:\n   IPv4 Address. . . . . . . . . . . : 10.7.0.2\n";
        let detected = detect_vpn_in_ipconfig(wg);
        assert!(detected.is_some());
        assert!(detected.unwrap().contains("другой VPN"));
    }
}
