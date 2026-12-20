use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

use crate::scanner::ScannedApp;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum VibeAppCategory {
    Ide,
    Cli,
    Assistant,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LaunchKind {
    ElectronApp,
    EnvGuiApp,
    CliAgent,
    AiTerminal,
    IsolatedBrowser,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VibeAppItem {
    pub id: String,
    pub name: String,
    pub subtitle: String,
    pub category: VibeAppCategory,
    pub badge: String,
    pub installed: bool,
    pub target_path: Option<String>,
    pub cli_command: Option<String>,
    pub process_name: Option<String>,
    pub icon_data_url: Option<String>,
    pub launch_kind: LaunchKind,
}

fn env_path(var: &str) -> Option<PathBuf> {
    std::env::var_os(var)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

fn find_first_existing(paths: &[PathBuf]) -> Option<PathBuf> {
    paths.iter().find(|p| p.exists()).cloned()
}

fn find_in_scanned<'a>(
    scanned: &'a [ScannedApp],
    exe_names: &[&str],
    require_path_substr: Option<&str>,
    exclude_path_substr: Option<&str>,
) -> Option<&'a ScannedApp> {
    for app in scanned {
        let proc_lower = app.process_name.to_ascii_lowercase();
        let path_lower = app.exe_path.to_ascii_lowercase();
        if let Some(req) = require_path_substr {
            if !path_lower.contains(&req.to_ascii_lowercase()) {
                continue;
            }
        }
        if let Some(excl) = exclude_path_substr {
            if path_lower.contains(&excl.to_ascii_lowercase()) {
                continue;
            }
        }
        if exe_names
            .iter()
            .any(|name| proc_lower == name.to_ascii_lowercase())
        {
            return Some(app);
        }
    }
    None
}

#[cfg(windows)]
fn extract_icon_for_path(path: &Path) -> Option<String> {
    use base64::engine::general_purpose::STANDARD;
    use base64::Engine;
    crate::scanner::windows::extract_exe_icon_png(path)
        .map(|bytes| format!("data:image/png;base64,{}", STANDARD.encode(bytes)))
}

#[cfg(not(windows))]
fn extract_icon_for_path(_path: &Path) -> Option<String> {
    None
}

#[cfg(windows)]
fn find_in_msix<'a>(
    msix_apps: &'a [crate::scanner::windows::MsixAppEntry],
    exe_names: &[&str],
    require_path_substr: Option<&str>,
    exclude_path_substr: Option<&str>,
) -> Option<&'a crate::scanner::windows::MsixAppEntry> {
    for entry in msix_apps {
        let path_lower = entry.real_exe_path.to_string_lossy().to_ascii_lowercase();
        if let Some(req) = require_path_substr {
            if !path_lower.contains(&req.to_ascii_lowercase()) {
                continue;
            }
        }
        if let Some(excl) = exclude_path_substr {
            if path_lower.contains(&excl.to_ascii_lowercase()) {
                continue;
            }
        }
        let proc_lower = entry
            .real_exe_path
            .file_name()
            .and_then(|f| f.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if exe_names
            .iter()
            .any(|name| proc_lower == name.to_ascii_lowercase())
        {
            return Some(entry);
        }
    }
    None
}

fn resolve_gui_target(
    scanned: &[ScannedApp],
    #[cfg(windows)] msix_apps: &[crate::scanner::windows::MsixAppEntry],
    candidate_paths: &[PathBuf],
    exe_names: &[&str],
    require_path_substr: Option<&str>,
    exclude_path_substr: Option<&str>,
) -> (Option<String>, Option<String>, Option<String>) {
    // 1. Prefer scanned app first so we inherit cached native PNG icon + exact install path
    if let Some(app) = find_in_scanned(scanned, exe_names, require_path_substr, exclude_path_substr) {
        let target = {
            #[cfg(target_os = "macos")]
            {
                // If exe_path is `/Applications/Cursor.app/Contents/MacOS/Cursor`, return the `.app` bundle path
                macos_bundle_root(Path::new(&app.exe_path))
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_else(|| app.exe_path.clone())
            }
            #[cfg(windows)]
            {
                // For MSIX apps, prefer AppExecutionAlias for launching so Windows grants
                // MSIX package identity while forwarding proxy CLI flags and env vars,
                // keeping the cached icon and real process_name from the package binary.
                let exe_lower = app.exe_path.to_ascii_lowercase();
                msix_apps
                    .iter()
                    .find(|m| m.real_exe_path.to_string_lossy().to_ascii_lowercase() == exe_lower)
                    .and_then(|m| m.launch_alias_path.as_ref())
                    .map(|alias| alias.to_string_lossy().into_owned())
                    .unwrap_or_else(|| app.exe_path.clone())
            }
            #[cfg(not(any(windows, target_os = "macos")))]
            {
                app.exe_path.clone()
            }
        };
        return (Some(target), Some(app.process_name.clone()), app.icon_data_url.clone());
    }

    // 1b. Windows MSIX fallback when scanned_apps is empty or uncached
    #[cfg(windows)]
    if let Some(msix) = find_in_msix(msix_apps, exe_names, require_path_substr, exclude_path_substr) {
        let icon = extract_icon_for_path(&msix.real_exe_path);
        let target = msix
            .launch_alias_path
            .as_ref()
            .unwrap_or(&msix.real_exe_path)
            .to_string_lossy()
            .into_owned();
        let proc_name = msix
            .real_exe_path
            .file_name()
            .and_then(|f| f.to_str())
            .map(String::from)
            .or_else(|| exe_names.first().map(|s| (*s).to_string()));
        return (Some(target), proc_name, icon);
    }

    #[cfg(target_os = "linux")]
    for name in exe_names {
        let binary = name.trim_end_matches(".exe").to_ascii_lowercase();
        if let Some(path) = find_cli_binary(&binary, exclude_path_substr) {
            if require_path_substr.is_none_or(|part| path.to_string_lossy().contains(part)) {
                return (Some(path.to_string_lossy().into_owned()), Some(binary), None);
            }
        }
    }

    // 2. Fallback to well-known direct install paths
    if let Some(path) = find_first_existing(candidate_paths) {
        let icon = extract_icon_for_path(&path);
        #[cfg(target_os = "macos")]
        let proc_name = std::process::Command::new("/usr/bin/plutil")
            .args(["-extract", "CFBundleExecutable", "raw"])
            .arg(path.join("Contents/Info.plist"))
            .output().ok().filter(|out| out.status.success())
            .and_then(|out| String::from_utf8(out.stdout).ok())
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .or_else(|| exe_names.first().map(|name| name.to_string()));
        #[cfg(not(target_os = "macos"))]
        let proc_name = exe_names
            .first()
            .map(|s| (*s).to_string())
            .or_else(|| {
                path.file_name()
                    .and_then(|f| f.to_str())
                    .map(String::from)
            });
        return (Some(path.to_string_lossy().into_owned()), proc_name, icon);
    }

    (None, exe_names.first().map(|s| (*s).to_string()), None)
}

#[cfg(target_os = "macos")]
fn macos_bundle_root(path: &Path) -> Option<PathBuf> {
    let mut cur = Some(path);
    while let Some(p) = cur {
        if p.extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("app"))
            .unwrap_or(false)
        {
            return Some(p.to_path_buf());
        }
        cur = p.parent();
    }
    None
}

fn find_cli_binary(cmd_name: &str, exclude_substr: Option<&str>) -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();

    if let Some(path_var) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path_var));
    }

    #[cfg(windows)]
    {
        if let Some(appdata) = env_path("APPDATA") {
            dirs.push(appdata.join("npm"));
        }
        if let Some(local) = env_path("LOCALAPPDATA") {
            dirs.push(local.join("pnpm"));
            dirs.push(local.join("Programs").join("Python").join("Scripts"));
        }
        if let Some(home) = env_path("USERPROFILE") {
            dirs.push(home.join(".local").join("bin"));
            dirs.push(home.join(".claude").join("local"));
            dirs.push(home.join(".bun").join("bin"));
            dirs.push(home.join(".cargo").join("bin"));
            dirs.push(home.join("scoop").join("shims"));
        }
    }

    #[cfg(not(windows))]
    {
        dirs.push(PathBuf::from("/opt/homebrew/bin"));
        dirs.push(PathBuf::from("/usr/local/bin"));
        if let Some(home) = env_path("HOME") {
            dirs.push(home.join(".local").join("bin"));
            dirs.push(home.join(".claude").join("local"));
            dirs.push(home.join(".npm-global").join("bin"));
            dirs.push(home.join(".bun").join("bin"));
            dirs.push(home.join(".cargo").join("bin"));
            let nvm_dir = home.join(".nvm").join("versions").join("node");
            if let Ok(entries) = std::fs::read_dir(&nvm_dir) {
                for entry in entries.flatten() {
                    dirs.push(entry.path().join("bin"));
                }
            }
        }
    }

    #[cfg(windows)]
    let candidates = [
        format!("{cmd_name}.exe"),
        format!("{cmd_name}.cmd"),
        format!("{cmd_name}.bat"),
        format!("{cmd_name}.ps1"),
    ];
    #[cfg(not(windows))]
    let candidates = [cmd_name.to_string()];

    for dir in dirs {
        if !dir.is_dir() {
            continue;
        }
        for fname in &candidates {
            let full = dir.join(fname);
            if full.is_file() {
                if let Some(excl) = exclude_substr {
                    if full
                        .to_string_lossy()
                        .to_ascii_lowercase()
                        .contains(&excl.to_ascii_lowercase())
                    {
                        continue;
                    }
                }
                return Some(full);
            }
        }
    }

    None
}

/// Builds the full curated catalog of 15 vibe-coder apps (IDEs, CLI agents, Desktop AI, AI Browser).
/// Installed tools are returned first (preserving catalog order), followed by uninstalled ones.
pub fn detect_vibe_apps(scanned_apps: &[ScannedApp]) -> Vec<VibeAppItem> {
    let local_app = env_path("LOCALAPPDATA");
    let home = env_path("USERPROFILE").or_else(|| env_path("HOME"));
    let pf = env_path("ProgramFiles").unwrap_or_else(|| PathBuf::from(r"C:\Program Files"));
    let pf86 =
        env_path("ProgramFiles(x86)").unwrap_or_else(|| PathBuf::from(r"C:\Program Files (x86)"));
    #[cfg(windows)]
    let msix_apps = crate::scanner::windows::scan_msix_apps();
    let resolve = |candidate_paths: &[PathBuf],
                   exe_names: &[&str],
                   require_path_substr: Option<&str>,
                   exclude_path_substr: Option<&str>| {
        #[cfg(windows)]
        {
            resolve_gui_target(
                scanned_apps,
                &msix_apps,
                candidate_paths,
                exe_names,
                require_path_substr,
                exclude_path_substr,
            )
        }
        #[cfg(not(windows))]
        {
            resolve_gui_target(
                scanned_apps,
                candidate_paths,
                exe_names,
                require_path_substr,
                exclude_path_substr,
            )
        }
    };

    let mut items: Vec<VibeAppItem> = Vec::with_capacity(15);

    // 1. Cursor
    {
        let mut paths = Vec::new();
        if cfg!(windows) {
            if let Some(la) = &local_app {
                paths.push(la.join("Programs").join("cursor").join("Cursor.exe"));
            }
            paths.push(pf.join("cursor").join("Cursor.exe"));
        } else {
            paths.push(PathBuf::from("/Applications/Cursor.app"));
            if let Some(h) = &home {
                paths.push(h.join("Applications").join("Cursor.app"));
            }
        }
        let exe_names = if cfg!(windows) { &["Cursor.exe"][..] } else { &["Cursor"][..] };
        let (target, proc_name, icon) = resolve(&paths, exe_names, None, None);
        items.push(VibeAppItem {
            id: "cursor".into(),
            name: "Cursor".into(),
            subtitle: "AI-редактор кода".into(),
            category: VibeAppCategory::Ide,
            badge: "IDE".into(),
            installed: target.is_some(),
            target_path: target,
            cli_command: None,
            process_name: proc_name,
            icon_data_url: icon,
            launch_kind: LaunchKind::ElectronApp,
        });
    }

    // 2. Antigravity
    {
        let mut paths = Vec::new();
        if cfg!(windows) {
            if let Some(la) = &local_app {
                paths.push(la.join("Programs").join("Antigravity").join("Antigravity.exe"));
            }
            paths.push(pf.join("Antigravity").join("Antigravity.exe"));
        } else {
            paths.push(PathBuf::from("/Applications/Antigravity.app"));
            if let Some(h) = &home {
                paths.push(h.join("Applications").join("Antigravity.app"));
            }
        }
        let exe_names = if cfg!(windows) { &["Antigravity.exe"][..] } else { &["Antigravity"][..] };
        let (target, proc_name, icon) = resolve(&paths, exe_names, None, None);
        items.push(VibeAppItem {
            id: "antigravity".into(),
            name: "Antigravity".into(),
            subtitle: "Агентная IDE от Google".into(),
            category: VibeAppCategory::Ide,
            badge: "IDE".into(),
            installed: target.is_some(),
            target_path: target,
            cli_command: None,
            process_name: proc_name,
            icon_data_url: icon,
            launch_kind: LaunchKind::ElectronApp,
        });
    }

    // 3. Windsurf
    {
        let mut paths = Vec::new();
        if cfg!(windows) {
            if let Some(la) = &local_app {
                paths.push(la.join("Programs").join("Windsurf").join("Windsurf.exe"));
            }
            paths.push(pf.join("Windsurf").join("Windsurf.exe"));
        } else {
            paths.push(PathBuf::from("/Applications/Windsurf.app"));
            if let Some(h) = &home {
                paths.push(h.join("Applications").join("Windsurf.app"));
            }
        }
        let exe_names = if cfg!(windows) { &["Windsurf.exe"][..] } else { &["Windsurf"][..] };
        let (target, proc_name, icon) = resolve(&paths, exe_names, None, None);
        items.push(VibeAppItem {
            id: "windsurf".into(),
            name: "Windsurf".into(),
            subtitle: "AI-редактор Codeium".into(),
            category: VibeAppCategory::Ide,
            badge: "IDE".into(),
            installed: target.is_some(),
            target_path: target,
            cli_command: None,
            process_name: proc_name,
            icon_data_url: icon,
            launch_kind: LaunchKind::ElectronApp,
        });
    }

    // 4. VS Code
    {
        let mut paths = Vec::new();
        if cfg!(windows) {
            if let Some(la) = &local_app {
                paths.push(la.join("Programs").join("Microsoft VS Code").join("Code.exe"));
            }
            paths.push(pf.join("Microsoft VS Code").join("Code.exe"));
        } else {
            paths.push(PathBuf::from("/Applications/Visual Studio Code.app"));
            if let Some(h) = &home {
                paths.push(h.join("Applications").join("Visual Studio Code.app"));
            }
        }
        let exe_names = if cfg!(windows) { &["Code.exe"][..] } else { &["Electron", "Code"][..] };
        let req_sub = if cfg!(windows) { None } else { Some("Visual Studio Code.app") };
        let (target, proc_name, icon) = resolve(&paths, exe_names, req_sub, None);
        items.push(VibeAppItem {
            id: "vscode".into(),
            name: "VS Code".into(),
            subtitle: "Редактор + Copilot / Cline".into(),
            category: VibeAppCategory::Ide,
            badge: "IDE".into(),
            installed: target.is_some(),
            target_path: target,
            cli_command: None,
            process_name: proc_name,
            icon_data_url: icon,
            launch_kind: LaunchKind::ElectronApp,
        });
    }

    // 5. Trae
    {
        let mut paths = Vec::new();
        if cfg!(windows) {
            if let Some(la) = &local_app {
                paths.push(la.join("Programs").join("Trae").join("Trae.exe"));
            }
            paths.push(pf.join("Trae").join("Trae.exe"));
        } else {
            paths.push(PathBuf::from("/Applications/Trae.app"));
            if let Some(h) = &home {
                paths.push(h.join("Applications").join("Trae.app"));
            }
        }
        let exe_names = if cfg!(windows) { &["Trae.exe"][..] } else { &["Trae"][..] };
        let (target, proc_name, icon) = resolve(&paths, exe_names, None, None);
        items.push(VibeAppItem {
            id: "trae".into(),
            name: "Trae".into(),
            subtitle: "AI IDE для разработки".into(),
            category: VibeAppCategory::Ide,
            badge: "IDE".into(),
            installed: target.is_some(),
            target_path: target,
            cli_command: None,
            process_name: proc_name,
            icon_data_url: icon,
            launch_kind: LaunchKind::ElectronApp,
        });
    }

    // 6. Zed
    {
        let mut paths = Vec::new();
        if cfg!(windows) {
            if let Some(la) = &local_app {
                paths.push(la.join("Programs").join("Zed").join("Zed.exe"));
            }
            paths.push(pf.join("Zed").join("Zed.exe"));
        } else {
            paths.push(PathBuf::from("/Applications/Zed.app"));
            if let Some(h) = &home {
                paths.push(h.join("Applications").join("Zed.app"));
            }
        }
        let exe_names = if cfg!(windows) { &["Zed.exe"][..] } else { &["zed", "Zed"][..] };
        let (target, proc_name, icon) = resolve(&paths, exe_names, None, None);
        items.push(VibeAppItem {
            id: "zed".into(),
            name: "Zed".into(),
            subtitle: "Быстрый редактор с ИИ".into(),
            category: VibeAppCategory::Ide,
            badge: "IDE".into(),
            installed: target.is_some(),
            target_path: target,
            cli_command: None,
            process_name: proc_name,
            icon_data_url: icon,
            launch_kind: LaunchKind::EnvGuiApp,
        });
    }

    // 7. Claude Code CLI (strictly exclude AnthropicClaude Desktop path!)
    {
        let found = find_cli_binary("claude", Some("anthropicclaude"));
        items.push(VibeAppItem {
            id: "claude_code".into(),
            name: "Claude Code".into(),
            subtitle: "Терминальный агент Anthropic".into(),
            category: VibeAppCategory::Cli,
            badge: "CLI".into(),
            installed: found.is_some(),
            target_path: found.map(|p| p.to_string_lossy().into_owned()),
            cli_command: Some("claude".into()),
            process_name: None,
            icon_data_url: None,
            launch_kind: LaunchKind::CliAgent,
        });
    }

    // 8. Codex CLI
    {
        let found = find_cli_binary("codex", None);
        items.push(VibeAppItem {
            id: "codex_cli".into(),
            name: "Codex CLI".into(),
            subtitle: "Терминальный агент OpenAI".into(),
            category: VibeAppCategory::Cli,
            badge: "CLI".into(),
            installed: found.is_some(),
            target_path: found.map(|p| p.to_string_lossy().into_owned()),
            cli_command: Some("codex".into()),
            process_name: None,
            icon_data_url: None,
            launch_kind: LaunchKind::CliAgent,
        });
    }

    // 9. Gemini CLI
    {
        let found = find_cli_binary("gemini", None);
        items.push(VibeAppItem {
            id: "gemini_cli".into(),
            name: "Gemini CLI".into(),
            subtitle: "Терминальный агент Google".into(),
            category: VibeAppCategory::Cli,
            badge: "CLI".into(),
            installed: found.is_some(),
            target_path: found.map(|p| p.to_string_lossy().into_owned()),
            cli_command: Some("gemini".into()),
            process_name: None,
            icon_data_url: None,
            launch_kind: LaunchKind::CliAgent,
        });
    }

    // 10. OpenCode
    {
        let found = find_cli_binary("opencode", None);
        items.push(VibeAppItem {
            id: "opencode".into(),
            name: "OpenCode".into(),
            subtitle: "Консольный ИИ-агент".into(),
            category: VibeAppCategory::Cli,
            badge: "CLI".into(),
            installed: found.is_some(),
            target_path: found.map(|p| p.to_string_lossy().into_owned()),
            cli_command: Some("opencode".into()),
            process_name: None,
            icon_data_url: None,
            launch_kind: LaunchKind::CliAgent,
        });
    }

    // 11. Aider
    {
        let found = find_cli_binary("aider", None);
        items.push(VibeAppItem {
            id: "aider".into(),
            name: "Aider".into(),
            subtitle: "AI pair-programming в консоли".into(),
            category: VibeAppCategory::Cli,
            badge: "CLI".into(),
            installed: found.is_some(),
            target_path: found.map(|p| p.to_string_lossy().into_owned()),
            cli_command: Some("aider".into()),
            process_name: None,
            icon_data_url: None,
            launch_kind: LaunchKind::CliAgent,
        });
    }

    // 12. AI Terminal (always available on any Windows/macOS machine)
    items.push(VibeAppItem {
        id: "ai_terminal".into(),
        name: "AI Терминал".into(),
        subtitle: "Консоль с прокси для любых команд".into(),
        category: VibeAppCategory::Cli,
        badge: "CLI".into(),
        installed: true,
        target_path: Some(if cfg!(windows) {
            "powershell.exe".into()
        } else {
            "/System/Applications/Utilities/Terminal.app".into()
        }),
        cli_command: None,
        process_name: None,
        icon_data_url: None,
        launch_kind: LaunchKind::AiTerminal,
    });

    // 13. Claude Desktop
    {
        let mut paths = Vec::new();
        if cfg!(windows) {
            if let Some(la) = &local_app {
                paths.push(la.join("AnthropicClaude").join("claude.exe"));
                paths.push(la.join("Microsoft").join("WindowsApps").join("Claude.exe"));
            }
        } else {
            paths.push(PathBuf::from("/Applications/Claude.app"));
            if let Some(h) = &home {
                paths.push(h.join("Applications").join("Claude.app"));
            }
        }
        let exe_names = if cfg!(windows) { &["claude.exe"][..] } else { &["Claude"][..] };
        let req_sub = if cfg!(windows) { Some("anthropic") } else { None };
        let (target, proc_name, icon) = resolve(&paths, exe_names, req_sub, None);
        items.push(VibeAppItem {
            id: "claude_desktop".into(),
            name: "Claude Desktop".into(),
            subtitle: "Десктоп-клиент Anthropic".into(),
            category: VibeAppCategory::Assistant,
            badge: "AI".into(),
            installed: target.is_some(),
            target_path: target,
            cli_command: None,
            process_name: proc_name,
            icon_data_url: icon,
            launch_kind: LaunchKind::ElectronApp,
        });
    }

    // 14. ChatGPT Desktop
    {
        let mut paths = Vec::new();
        if cfg!(windows) {
            if let Some(la) = &local_app {
                paths.push(la.join("Programs").join("ChatGPT").join("ChatGPT.exe"));
                paths.push(la.join("Microsoft").join("WindowsApps").join("chatgpt-desktop.exe"));
                paths.push(la.join("Microsoft").join("WindowsApps").join("ChatGPT.exe"));
            }
            paths.push(pf.join("ChatGPT").join("ChatGPT.exe"));
        } else {
            paths.push(PathBuf::from("/Applications/ChatGPT.app"));
            if let Some(h) = &home {
                paths.push(h.join("Applications").join("ChatGPT.app"));
            }
        }
        let exe_names = if cfg!(windows) { &["ChatGPT.exe"][..] } else { &["ChatGPT"][..] };
        let (target, proc_name, icon) = resolve(&paths, exe_names, None, None);
        items.push(VibeAppItem {
            id: "chatgpt_desktop".into(),
            name: "ChatGPT".into(),
            subtitle: "Десктоп-клиент OpenAI".into(),
            category: VibeAppCategory::Assistant,
            badge: "AI".into(),
            installed: target.is_some(),
            target_path: target,
            cli_command: None,
            process_name: proc_name,
            icon_data_url: icon,
            launch_kind: if cfg!(windows) {
                LaunchKind::ElectronApp
            } else {
                LaunchKind::EnvGuiApp
            },
        });
    }

    // 15. AI Browser (first installed Chromium browser launched with isolated profile)
    {
        let browser_candidates: Vec<(&str, Vec<PathBuf>, Vec<&str>)> = if cfg!(windows) {
            vec![
                (
                    "Chrome",
                    vec![
                        pf.join("Google").join("Chrome").join("Application").join("chrome.exe"),
                        pf86.join("Google").join("Chrome").join("Application").join("chrome.exe"),
                    ],
                    vec!["chrome.exe"],
                ),
                (
                    "Brave",
                    vec![
                        pf.join("BraveSoftware")
                            .join("Brave-Browser")
                            .join("Application")
                            .join("brave.exe"),
                        local_app
                            .clone()
                            .unwrap_or_default()
                            .join("BraveSoftware")
                            .join("Brave-Browser")
                            .join("Application")
                            .join("brave.exe"),
                    ],
                    vec!["brave.exe"],
                ),
                (
                    "Edge",
                    vec![
                        pf86.join("Microsoft").join("Edge").join("Application").join("msedge.exe"),
                        pf.join("Microsoft").join("Edge").join("Application").join("msedge.exe"),
                    ],
                    vec!["msedge.exe"],
                ),
                (
                    "Яндекс Браузер",
                    vec![local_app
                        .clone()
                        .unwrap_or_default()
                        .join("Yandex")
                        .join("YandexBrowser")
                        .join("Application")
                        .join("browser.exe")],
                    vec!["browser.exe"],
                ),
            ]
        } else {
            vec![
                (
                    "Chrome",
                    vec![PathBuf::from("/Applications/Google Chrome.app")],
                    vec!["Google Chrome"],
                ),
                (
                    "Brave",
                    vec![PathBuf::from("/Applications/Brave Browser.app")],
                    vec!["Brave Browser"],
                ),
                (
                    "Arc",
                    vec![PathBuf::from("/Applications/Arc.app")],
                    vec!["Arc"],
                ),
                (
                    "Edge",
                    vec![PathBuf::from("/Applications/Microsoft Edge.app")],
                    vec!["Microsoft Edge"],
                ),
            ]
        };

        let mut matched: Option<(&str, String, Option<String>)> = None;
        for (label, paths, procs) in browser_candidates {
            let (target, _, icon) = resolve(&paths, &procs, None, None);
            if let Some(t) = target {
                matched = Some((label, t, icon));
                break;
            }
        }

        let (installed, subtitle, target, icon) = match matched {
            Some((label, t, ic)) => (
                true,
                format!("Отдельное окно {label} под нейросети"),
                Some(t),
                ic,
            ),
            None => (
                false,
                "Отдельное окно под нейросети".into(),
                None,
                None,
            ),
        };

        items.push(VibeAppItem {
            id: "ai_browser".into(),
            name: "AI Браузер".into(),
            subtitle,
            category: VibeAppCategory::Assistant,
            badge: "WEB".into(),
            installed,
            target_path: target,
            cli_command: None,
            process_name: None,
            icon_data_url: icon,
            launch_kind: LaunchKind::IsolatedBrowser,
        });
    }

    // Sort: installed tools first (preserving catalog order), then uninstalled tools
    let mut installed_items = Vec::new();
    let mut missing_items = Vec::new();
    for item in items {
        if item.installed {
            installed_items.push(item);
        } else {
            missing_items.push(item);
        }
    }
    installed_items.extend(missing_items);
    installed_items
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn returns_full_curated_vibe_catalog_with_ai_terminal_installed() {
        let catalog = detect_vibe_apps(&[]);
        assert_eq!(catalog.len(), 15);
        assert!(catalog
            .iter()
            .any(|a| a.id == "ai_terminal" && a.installed));
        assert!(catalog.iter().any(|a| a.id == "cursor"));
        assert!(catalog.iter().any(|a| a.id == "antigravity"));
        assert!(catalog.iter().any(|a| a.id == "claude_code"));
        assert!(catalog.iter().any(|a| a.id == "ai_browser"));

        // Verify all installed apps appear before uninstalled ones
        let mut seen_uninstalled = false;
        for item in &catalog {
            if !item.installed {
                seen_uninstalled = true;
            } else {
                assert!(
                    !seen_uninstalled,
                    "installed item '{}' appeared after uninstalled item",
                    item.id
                );
            }
        }
    }

    #[test]
    fn resolves_chatgpt_desktop_from_scanned_app_with_process_name() {
        let scanned = vec![ScannedApp {
            id: "app-chatgpt".into(),
            display_name: "ChatGPT".into(),
            exe_path: if cfg!(windows) {
                r"C:\Program Files\WindowsApps\OpenAI.Codex_26.1215.5372.0_x64__2p2nqsd0c76g0\app\ChatGPT.exe".into()
            } else {
                "/Applications/ChatGPT.app/Contents/MacOS/ChatGPT".into()
            },
            process_name: if cfg!(windows) {
                "ChatGPT.exe".into()
            } else {
                "ChatGPT".into()
            },
            install_dir_regex: None,
            match_mode: ibr_proxy_shared::models::MatchMode::DirAndExe,
            icon_data_url: Some("data:image/png;base64,TESTICON".into()),
        }];

        let catalog = detect_vibe_apps(&scanned);
        let chatgpt = catalog
            .iter()
            .find(|a| a.id == "chatgpt_desktop")
            .expect("chatgpt_desktop item missing");
        assert!(chatgpt.installed);
        assert!(chatgpt.target_path.is_some());
        assert_eq!(
            chatgpt.process_name.as_deref(),
            Some(if cfg!(windows) { "ChatGPT.exe" } else { "ChatGPT" })
        );
        assert_eq!(
            chatgpt.icon_data_url.as_deref(),
            Some("data:image/png;base64,TESTICON")
        );
        assert_eq!(
            chatgpt.launch_kind,
            if cfg!(windows) {
                LaunchKind::ElectronApp
            } else {
                LaunchKind::EnvGuiApp
            }
        );
    }

    #[cfg(windows)]
    #[test]
    fn windows_live_scan_detects_msix_chatgpt_when_installed() {
        let scanned = crate::scanner::scan_installed_apps();
        let catalog = detect_vibe_apps(&scanned);
        let chatgpt = catalog
            .iter()
            .find(|a| a.id == "chatgpt_desktop")
            .expect("chatgpt_desktop item missing");
        eprintln!(
            "live chatgpt_desktop: installed={}, target_path={:?}, process_name={:?}, has_icon={}, icon_len={}, launch_kind={:?}",
            chatgpt.installed,
            chatgpt.target_path,
            chatgpt.process_name,
            chatgpt.icon_data_url.is_some(),
            chatgpt.icon_data_url.as_deref().map(str::len).unwrap_or(0),
            chatgpt.launch_kind
        );

        let msix_chatgpt = crate::scanner::windows::scan_msix_apps()
            .into_iter()
            .find(|m| {
                m.real_exe_path
                    .file_name()
                    .and_then(|f| f.to_str())
                    .map(|f| f.eq_ignore_ascii_case("ChatGPT.exe"))
                    .unwrap_or(false)
            });
        if let Some(msix) = msix_chatgpt {
            assert!(chatgpt.installed, "MSIX ChatGPT found but not marked installed");
            assert_eq!(chatgpt.process_name.as_deref(), Some("ChatGPT.exe"));
            assert_eq!(chatgpt.launch_kind, LaunchKind::ElectronApp);
            assert!(
                chatgpt.icon_data_url.is_some(),
                "expected extracted ChatGPT icon"
            );
            if let Some(alias) = msix.launch_alias_path {
                assert_eq!(
                    chatgpt.target_path.as_deref(),
                    Some(alias.to_string_lossy().as_ref())
                );
            }
        }
    }
}
