#[cfg(target_os = "macos")]
pub mod platform {
    use std::fs;
    use std::process::Command;

    pub const PLIST_LABEL: &str = "su.increase.ibr-proxy.service";
    pub const PLIST_PATH: &str = "/Library/LaunchDaemons/su.increase.ibr-proxy.service.plist";

    pub fn install_and_start_daemon() -> Result<(), String> {
        let exe_path = std::env::current_exe()
            .map_err(|e| format!("Не удалось определить путь к ibr-proxy-service: {e}"))?;
        let exe_str = exe_path.to_string_lossy();

        let plist = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>{PLIST_LABEL}</string>
    <key>ProgramArguments</key>
    <array>
        <string>{exe_str}</string>
        <string>--console</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
    <key>KeepAlive</key>
    <true/>
</dict>
</plist>
"#
        );

        let _ = Command::new("launchctl")
            .args(["bootout", "system", PLIST_PATH])
            .status();

        fs::write(PLIST_PATH, plist)
            .map_err(|e| format!("Не удалось записать LaunchDaemon plist (нужны права root): {e}"))?;

        let status = Command::new("launchctl")
            .args(["bootstrap", "system", PLIST_PATH])
            .status()
            .map_err(|e| format!("Ошибка запуска launchctl: {e}"))?;

        if !status.success() {
            return Err("launchctl bootstrap system завершился с ошибкой".into());
        }
        Ok(())
    }

    pub fn uninstall_daemon() -> Result<(), String> {
        let _ = Command::new("launchctl")
            .args(["bootout", "system", PLIST_PATH])
            .status();
        let _ = fs::remove_file(PLIST_PATH);
        crate::mac_dns::platform::restore()?;
        Ok(())
    }
}
