use ibr_proxy_shared::mac_routes::conflicts;
use std::{process::Command, time::Duration};

fn scutil(action: &str, id: &str) -> Result<String, String> {
    let mut cmd = Command::new("/usr/sbin/scutil");
    cmd.args(["--nc", action]);
    if !id.is_empty() {
        cmd.arg(id);
    }
    let output = cmd.output().ok().filter(|o| o.status.success()).ok_or(
        "Не удалось выполнить команду VPN в macOS. Проверьте подключение в настройках VPN.",
    )?;
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn connected(line: &str) -> Option<(&str, &str)> {
    let rest = line
        .trim_start_matches([' ', '*'])
        .strip_prefix("(Connected)")?;
    let id = rest.split_whitespace().next()?;
    let (_, tail) = rest.split_once('"')?;
    Some((id, tail.rsplit_once('"')?.0))
}

fn bound(id: &str, interface: &str) -> bool {
    scutil("status", id).is_ok_and(|s| {
        s.lines().next() == Some("Connected")
            && s.lines().any(|line| {
                line.split_once(':').is_some_and(|(key, value)| {
                    key.trim() == "InterfaceName" && value.trim() == interface
                })
            })
    })
}

pub async fn prepare(running: bool) -> Result<(), String> {
    let mut routes = conflicts(running)?;
    if routes.is_empty() {
        return Ok(());
    }
    let list = scutil("list", "")?;
    let mut targets = vec![];
    for (id, name) in list.lines().filter_map(connected) {
        if let Some(interface) = routes.iter().find(|i| bound(id, i)).cloned() {
            routes.remove(&interface);
            targets.push((id, name, interface));
        }
    }
    if let Some(i) = routes.first() {
        return Err(format!("Не удалось определить владельца маршрута {i}. Отключите туннель в его приложении и повторите запуск."));
    }
    let names = targets
        .iter()
        .map(|(_, name, i)| format!("{name} ({i})"))
        .collect::<Vec<_>>()
        .join("\n");
    let prompt=format!("Отключить VPN и запустить IBR Proxy?\n\n{names}\n\nСоединения могут прерваться, а трафик — пойти напрямую. IBR Proxy не включит прежний VPN обратно, даже если запуск не удастся.");
    let result=tokio::process::Command::new("/usr/bin/osascript").args(["-e",r#"on run argv
display dialog (item 1 of argv) with title "IBR Proxy" buttons {"Отмена", "Отключить VPN"} default button 1 cancel button 1 with icon caution
end run"#,&prompt]).output().await.map_err(|_|"Не удалось запросить подтверждение отключения VPN.")?;
    if !result.status.success() {
        return Err("Переключение отменено. VPN не отключён.".into());
    }
    for (id, _, interface) in targets {
        if bound(id, &interface) {
            scutil("stop", id)?;
        }
    }
    for _ in 0..40 {
        tokio::time::sleep(Duration::from_millis(250)).await;
        if conflicts(running)?.is_empty() {
            return Ok(());
        }
    }
    Err("Маршрут VPN остался активным. Проверьте автоподключение в приложении VPN.".into())
}

#[test]
fn only_connected_profiles() {
    assert_eq!(
        connected("* (Connected)  abc VPN (provider) \"My VPN\" [VPN:x]"),
        Some(("abc", "My VPN"))
    );
    assert_eq!(connected("* (Disconnected) abc VPN \"Other\""), None);
}
