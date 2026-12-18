use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PresetCategory {
    Ide,
    Cli,
    Browser,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VibePreset {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub category: PresetCategory,
    pub detected: bool,
    pub process_names: Vec<String>,
    pub path_regexes: Vec<String>,
}

fn dir_regex_win(path: &PathBuf) -> String {
    let clean = path.to_string_lossy().replace('/', "\\");
    let clean = clean.trim_end_matches('\\');
    format!("(?i)^{}\\\\.*$", regex::escape(clean))
}

fn dir_regex_mac(path: &PathBuf) -> String {
    let clean = path.to_string_lossy();
    let clean = clean.trim_end_matches('/');
    format!("^{}/.*$", regex::escape(clean))
}

fn existing_dir_regexes(paths: &[PathBuf]) -> (bool, Vec<String>) {
    let mut found = false;
    let mut regexes = Vec::new();
    for p in paths {
        if p.exists() {
            found = true;
            if cfg!(windows) {
                regexes.push(dir_regex_win(p));
            } else {
                regexes.push(dir_regex_mac(p));
            }
        }
    }
    (found, regexes)
}

pub fn detect_presets() -> Vec<VibePreset> {
    let local_app = std::env::var("LOCALAPPDATA").map(PathBuf::from).ok();
    let roaming_app = std::env::var("APPDATA").map(PathBuf::from).ok();
    let user_home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .map(PathBuf::from)
        .ok();
    let pf = std::env::var("ProgramFiles")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(r"C:\Program Files"));
    let pf86 = std::env::var("ProgramFiles(x86)")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(r"C:\Program Files (x86)"));

    let mut presets = Vec::new();

    // 1. Cursor
    {
        let mut dirs = Vec::new();
        if cfg!(windows) {
            if let Some(la) = &local_app {
                dirs.push(la.join("Programs").join("cursor"));
            }
            dirs.push(pf.join("cursor"));
        } else {
            dirs.push(PathBuf::from("/Applications/Cursor.app"));
        }
        let (detected, regexes) = existing_dir_regexes(&dirs);
        presets.push(VibePreset {
            id: "cursor".into(),
            title: "Cursor".into(),
            subtitle: "ИИ-редактор и дочерние процессы".into(),
            category: PresetCategory::Ide,
            detected,
            process_names: if cfg!(windows) {
                vec!["Cursor.exe".into()]
            } else {
                vec!["Cursor".into()]
            },
            path_regexes: regexes,
        });
    }

    // 2. Antigravity
    {
        let mut dirs = Vec::new();
        if cfg!(windows) {
            if let Some(la) = &local_app {
                dirs.push(la.join("Programs").join("Antigravity"));
            }
            if let Some(home) = &user_home {
                dirs.push(home.join(".gemini").join("antigravity"));
            }
        } else {
            dirs.push(PathBuf::from("/Applications/Antigravity.app"));
            if let Some(home) = &user_home {
                dirs.push(home.join(".gemini").join("antigravity"));
            }
        }
        let (detected, regexes) = existing_dir_regexes(&dirs);
        presets.push(VibePreset {
            id: "antigravity".into(),
            title: "Antigravity".into(),
            subtitle: "IDE, языковой сервер и агенты".into(),
            category: PresetCategory::Ide,
            detected,
            process_names: if cfg!(windows) {
                vec![
                    "Antigravity.exe".into(),
                    "language_server_windows_x64.exe".into(),
                ]
            } else {
                vec!["Antigravity".into()]
            },
            path_regexes: regexes,
        });
    }

    // 3. VS Code
    {
        let mut dirs = Vec::new();
        if cfg!(windows) {
            if let Some(la) = &local_app {
                dirs.push(la.join("Programs").join("Microsoft VS Code"));
            }
            dirs.push(pf.join("Microsoft VS Code"));
        } else {
            dirs.push(PathBuf::from("/Applications/Visual Studio Code.app"));
        }
        let (detected, regexes) = existing_dir_regexes(&dirs);
        presets.push(VibePreset {
            id: "vscode".into(),
            title: "VS Code".into(),
            subtitle: "Редактор и расширения ИИ".into(),
            category: PresetCategory::Ide,
            detected,
            process_names: if cfg!(windows) {
                vec!["Code.exe".into()]
            } else {
                vec!["Code".into()]
            },
            path_regexes: regexes,
        });
    }

    // 4. Claude Desktop
    {
        let mut dirs = Vec::new();
        if cfg!(windows) {
            if let Some(la) = &local_app {
                dirs.push(la.join("AnthropicClaude"));
            }
        } else {
            dirs.push(PathBuf::from("/Applications/Claude.app"));
        }
        let (detected, regexes) = existing_dir_regexes(&dirs);
        presets.push(VibePreset {
            id: "claude_desktop".into(),
            title: "Claude Desktop".into(),
            subtitle: "Десктоп-клиент Anthropic".into(),
            category: PresetCategory::Ide,
            detected,
            process_names: if cfg!(windows) {
                vec!["claude.exe".into()]
            } else {
                vec!["Claude".into()]
            },
            path_regexes: regexes,
        });
    }

    // 5. AI CLI (Claude Code / Codex / Gemini CLI / Node / Bun)
    {
        let mut regexes = Vec::new();
        let mut detected = false;
        if cfg!(windows) {
            if let Some(ra) = &roaming_app {
                let npm_anthropic = ra.join("npm").join("node_modules").join("@anthropic-ai");
                if npm_anthropic.exists() {
                    detected = true;
                    regexes.push(dir_regex_win(&npm_anthropic));
                }
            }
            if let Some(home) = &user_home {
                let local_bin = home.join(".local").join("bin");
                if local_bin.join("claude.exe").exists() {
                    detected = true;
                }
            }
            if pf.join("nodejs").join("node.exe").exists() {
                detected = true;
            }
        } else {
            if PathBuf::from("/usr/local/bin/node").exists()
                || PathBuf::from("/opt/homebrew/bin/node").exists()
            {
                detected = true;
            }
        }

        presets.push(VibePreset {
            id: "ai_cli".into(),
            title: "Claude Code & AI CLI".into(),
            subtitle: "Терминальные агенты (claude, codex, gemini, node)".into(),
            category: PresetCategory::Cli,
            detected,
            process_names: if cfg!(windows) {
                vec![
                    "claude.exe".into(),
                    "codex.exe".into(),
                    "gemini.exe".into(),
                    "node.exe".into(),
                    "bun.exe".into(),
                ]
            } else {
                vec![
                    "claude".into(),
                    "codex".into(),
                    "gemini".into(),
                    "node".into(),
                    "bun".into(),
                ]
            },
            path_regexes: regexes,
        });
    }

    // 6. Common Browsers (only shown if installed on this machine)
    let browsers: Vec<(&str, &str, Vec<PathBuf>, Vec<&str>)> = if cfg!(windows) {
        vec![
            (
                "browser_chrome",
                "Google Chrome",
                vec![
                    pf.join("Google").join("Chrome"),
                    pf86.join("Google").join("Chrome"),
                ],
                vec!["chrome.exe"],
            ),
            (
                "browser_edge",
                "Microsoft Edge",
                vec![
                    pf86.join("Microsoft").join("Edge"),
                    pf.join("Microsoft").join("Edge"),
                ],
                vec!["msedge.exe"],
            ),
            (
                "browser_brave",
                "Brave",
                vec![
                    pf.join("BraveSoftware").join("Brave-Browser"),
                    local_app
                        .clone()
                        .unwrap_or_default()
                        .join("BraveSoftware")
                        .join("Brave-Browser"),
                ],
                vec!["brave.exe"],
            ),
            (
                "browser_firefox",
                "Firefox",
                vec![pf.join("Mozilla Firefox"), pf86.join("Mozilla Firefox")],
                vec!["firefox.exe"],
            ),
            (
                "browser_yandex",
                "Яндекс Браузер",
                vec![local_app
                    .clone()
                    .unwrap_or_default()
                    .join("Yandex")
                    .join("YandexBrowser")],
                vec!["browser.exe"],
            ),
        ]
    } else {
        vec![
            (
                "browser_chrome",
                "Google Chrome",
                vec![PathBuf::from("/Applications/Google Chrome.app")],
                vec!["Google Chrome"],
            ),
            (
                "browser_arc",
                "Arc",
                vec![PathBuf::from("/Applications/Arc.app")],
                vec!["Arc"],
            ),
            (
                "browser_brave",
                "Brave",
                vec![PathBuf::from("/Applications/Brave Browser.app")],
                vec!["Brave Browser"],
            ),
            (
                "browser_firefox",
                "Firefox",
                vec![PathBuf::from("/Applications/Firefox.app")],
                vec!["firefox"],
            ),
        ]
    };

    for (id, title, dirs, procs) in browsers {
        let (detected, regexes) = existing_dir_regexes(&dirs);
        if detected {
            presets.push(VibePreset {
                id: id.into(),
                title: title.into(),
                subtitle: "Отдельный браузер для нейросетей".into(),
                category: PresetCategory::Browser,
                detected: true,
                process_names: procs.into_iter().map(String::from).collect(),
                path_regexes: regexes,
            });
        }
    }

    presets
}

pub fn expand_enabled_presets(enabled_ids: &[String]) -> (Vec<String>, Vec<String>) {
    let all = detect_presets();
    let mut names = BTreeSet::new();
    let mut regexes = BTreeSet::new();
    for preset in all {
        if enabled_ids.iter().any(|id| id == &preset.id) {
            for n in preset.process_names {
                names.insert(n);
            }
            for r in preset.path_regexes {
                regexes.insert(r);
            }
        }
    }
    (names.into_iter().collect(), regexes.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_presets_and_expands_ai_cli() {
        let list = detect_presets();
        assert!(list.iter().any(|p| p.id == "cursor"));
        assert!(list.iter().any(|p| p.id == "antigravity"));
        assert!(list.iter().any(|p| p.id == "ai_cli"));

        let (names, _) = expand_enabled_presets(&["ai_cli".into()]);
        assert!(names.iter().any(|n| n.starts_with("claude")));
        assert!(names.iter().any(|n| n.starts_with("node")));
    }
}
