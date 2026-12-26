//! macOS keeps asking the router for DNS around the tunnel, so, like Clash Verge, the system-wide
//! mode sets a public DNS server on the active network service. Its traffic then enters the TUN,
//! where mihomo answers it. The previous value is saved on disk and restored on stop, on
//! uninstall and on the next start of the service after a crash or reboot.

/// Reachable directly as well, so names still resolve if the service dies before restoring.
#[cfg(target_os = "macos")]
const TUNNEL_DNS: &str = "8.8.8.8";

/// Finds the network service (e.g. "Wi-Fi") that owns `device` (e.g. "en0")
/// in the output of `networksetup -listnetworkserviceorder`.
#[cfg(any(target_os = "macos", test))]
fn service_for_device(list: &str, device: &str) -> Option<String> {
    let mut name = None;
    for line in list.lines() {
        let line = line.trim();
        if line.starts_with("(Hardware Port:") {
            if line.trim_end_matches(')').rsplit("Device:").next()?.trim() == device {
                return name;
            }
        } else if let Some((index, rest)) = line.strip_prefix('(').and_then(|l| l.split_once(") ")) {
            if index == "*" || index.chars().all(|c| c.is_ascii_digit()) {
                name = Some(rest.to_string());
            }
        }
    }
    None
}

#[cfg(any(target_os = "macos", test))]
fn addresses(text: &str) -> Vec<String> {
    text.split_whitespace()
        .filter(|word| word.parse::<std::net::IpAddr>().is_ok())
        .map(str::to_string)
        .collect()
}

#[cfg(target_os = "macos")]
pub mod platform {
    use super::*;
    use serde::{Deserialize, Serialize};
    use std::process::Command;

    const STATE_DIR: &str = "/Library/Application Support/su.increase.ibr-proxy";
    const STATE_FILE: &str = "/Library/Application Support/su.increase.ibr-proxy/dns.json";

    #[derive(Serialize, Deserialize)]
    pub struct Saved {
        service: String,
        /// Servers entered by the user; empty means "from the router".
        manual: Vec<String>,
        /// Servers that were really in use, for mihomo's own lookups.
        pub resolvers: Vec<String>,
    }

    fn run(program: &str, args: &[&str]) -> Result<String, String> {
        let out = Command::new(program)
            .args(args)
            .output()
            .map_err(|e| format!("{program}: {e}"))?;
        if out.status.success() {
            Ok(String::from_utf8_lossy(&out.stdout).into_owned())
        } else {
            Err(format!("{program}: {}", out.status))
        }
    }

    fn set(service: &str, servers: &[String]) -> Result<(), String> {
        let mut args = vec!["-setdnsservers", service];
        if servers.is_empty() {
            args.push("empty");
        }
        args.extend(servers.iter().map(String::as_str));
        run("/usr/sbin/networksetup", &args).map(|_| ())
    }

    fn load() -> Option<Saved> {
        serde_json::from_str(&std::fs::read_to_string(STATE_FILE).ok()?).ok()
    }

    /// Reads the current settings. While they are replaced, returns the saved ones.
    pub fn current() -> Result<Saved, String> {
        let route = run("/sbin/route", &["-n", "get", "default"])?;
        let device = route
            .lines()
            .find_map(|l| l.trim().strip_prefix("interface:"))
            .ok_or("нет активной сети")?
            .trim()
            .to_string();
        let list = run("/usr/sbin/networksetup", &["-listnetworkserviceorder"])?;
        let service = service_for_device(&list, &device)
            .ok_or_else(|| format!("нет сетевой службы для {device}"))?;
        if let Some(saved) = load() {
            if saved.service == service {
                return Ok(saved);
            }
            restore()?;
        }
        let manual = addresses(&run("/usr/sbin/networksetup", &["-getdnsservers", &service])?);
        let resolvers = if manual.is_empty() {
            let conf = std::fs::read_to_string("/etc/resolv.conf").unwrap_or_default();
            conf.lines()
                .filter_map(|l| l.trim().strip_prefix("nameserver"))
                .flat_map(addresses)
                .collect()
        } else {
            manual.clone()
        };
        Ok(Saved {
            service,
            manual,
            resolvers,
        })
    }

    /// Saves the previous value first: a crash in between must not lose it.
    pub fn apply(saved: &Saved) -> Result<(), String> {
        std::fs::create_dir_all(STATE_DIR).map_err(|e| e.to_string())?;
        let text = serde_json::to_string(saved).map_err(|e| e.to_string())?;
        std::fs::write(STATE_FILE, text).map_err(|e| e.to_string())?;
        set(&saved.service, &[TUNNEL_DNS.to_string()])
    }

    /// Returns true if there was something to restore.
    pub fn restore() -> Result<bool, String> {
        let Some(saved) = load() else {
            return Ok(false);
        };
        set(&saved.service, &saved.manual)?;
        std::fs::remove_file(STATE_FILE).map_err(|e| e.to_string())?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_service_by_device() {
        let list = "An asterisk (*) denotes that a network service is disabled.\n\
            (1) USB 10/100 LAN\n(Hardware Port: USB 10/100 LAN, Device: en7)\n\n\
            (*) Old (2)\n(Hardware Port: Old, Device: en9)\n\n\
            (2) Wi-Fi\n(Hardware Port: Wi-Fi, Device: en0)\n";
        assert_eq!(service_for_device(list, "en0").as_deref(), Some("Wi-Fi"));
        assert_eq!(service_for_device(list, "en7").as_deref(), Some("USB 10/100 LAN"));
        assert_eq!(service_for_device(list, "en1"), None);
    }

    #[test]
    fn keeps_only_addresses() {
        assert!(addresses("There aren't any DNS Servers set on Wi-Fi.").is_empty());
        assert_eq!(addresses("1.1.1.1\n2606:4700::1111\n"), ["1.1.1.1", "2606:4700::1111"]);
    }
}
