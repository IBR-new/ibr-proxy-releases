use std::{collections::BTreeSet, process::Command};

pub fn conflicts(running: bool) -> Result<BTreeSet<String>, String> {
    let out = Command::new("/usr/sbin/netstat")
        .args(["-rn", "-f", "inet"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .ok_or("Не удалось проверить маршруты macOS.")?;
    Ok(parse(&String::from_utf8_lossy(&out.stdout), running))
}

fn parse(table: &str, running: bool) -> BTreeSet<String> {
    let mut interfaces = BTreeSet::new();
    let mut own = None;
    for line in table.lines() {
        let mut fields = line.split_whitespace();
        let (
            Some("default" | "0/1" | "128/1" | "128.0/1"),
            Some(gateway),
            Some(flags),
            Some(interface),
        ) = (fields.next(), fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        if !interface.starts_with("utun") || flags.contains('I') {
            continue;
        }
        // Only discount one service tunnel, and only while its child is alive.
        if running && matches!(gateway, "172.19.0.1" | "198.18.0.1") && own.get_or_insert(interface) == &interface {
            continue;
        }
        interfaces.insert(interface.to_owned());
    }
    interfaces
}

#[test]
fn concurrent_tunnels() {
    let routes="128.0/1 172.19.0.1 UGSc utun19\ndefault link#35 UCSg utun20\ndefault link#12 UCSIg utun3\n0/1 link#35 UGSc utun20";
    assert_eq!(parse(routes, false).len(), 2);
    assert_eq!(parse(routes, true), BTreeSet::from(["utun20".to_string()]));
}
