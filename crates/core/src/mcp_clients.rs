//! Agents that take saispace through their own MCP config file: where that
//! file lives, which key holds the servers and what an entry looks like.
//! `sai setup <client>` writes it and `sai doctor` checks it.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum McpClient {
    Cursor,
    Windsurf,
    Vscode,
    Codex,
    GeminiCli,
    Antigravity,
    ClaudeDesktop,
    Zed,
    Cline,
    RooCode,
    KiloCode,
    Amp,
    QwenCode,
    Crush,
    Kiro,
    Junie,
    CopilotCli,
    Droid,
    Continue,
    LmStudio,
}

/// How a client spells the server's transport, when it asks for one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transport {
    Implicit,
    Stdio,
    /// GitHub Copilot CLI: `"type": "local"` plus the tools it may call.
    CopilotLocal,
}

/// The file format the client's config uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigFormat {
    Json,
    /// Codex: a `[mcp_servers.<name>]` table in `config.toml`.
    Toml,
}

impl McpClient {
    pub const ALL: [Self; 20] = [
        Self::Cursor,
        Self::Windsurf,
        Self::Vscode,
        Self::Codex,
        Self::GeminiCli,
        Self::Antigravity,
        Self::ClaudeDesktop,
        Self::Zed,
        Self::Cline,
        Self::RooCode,
        Self::KiloCode,
        Self::Amp,
        Self::QwenCode,
        Self::Crush,
        Self::Kiro,
        Self::Junie,
        Self::CopilotCli,
        Self::Droid,
        Self::Continue,
        Self::LmStudio,
    ];

    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Cursor => "Cursor",
            Self::Windsurf => "Windsurf",
            Self::Vscode => "VS Code",
            Self::Codex => "Codex",
            Self::GeminiCli => "Gemini CLI",
            Self::Antigravity => "Antigravity",
            Self::ClaudeDesktop => "Claude Desktop",
            Self::Zed => "Zed",
            Self::Cline => "Cline",
            Self::RooCode => "Roo Code",
            Self::KiloCode => "Kilo Code",
            Self::Amp => "Amp",
            Self::QwenCode => "Qwen Code",
            Self::Crush => "Crush",
            Self::Kiro => "Kiro",
            Self::Junie => "Junie",
            Self::CopilotCli => "Copilot CLI",
            Self::Droid => "Factory Droid",
            Self::Continue => "Continue",
            Self::LmStudio => "LM Studio",
        }
    }

    /// Name the server reports as author of what it saves; also the
    /// `sai setup` subcommand that wires the client.
    #[must_use]
    pub fn agent_name(self) -> &'static str {
        match self {
            Self::Cursor => "cursor",
            Self::Windsurf => "windsurf",
            Self::Vscode => "vscode",
            Self::Codex => "codex",
            Self::GeminiCli => "gemini-cli",
            Self::Antigravity => "antigravity",
            Self::ClaudeDesktop => "claude-desktop",
            Self::Zed => "zed",
            Self::Cline => "cline",
            Self::RooCode => "roo-code",
            Self::KiloCode => "kilo-code",
            Self::Amp => "amp",
            Self::QwenCode => "qwen-code",
            Self::Crush => "crush",
            Self::Kiro => "kiro",
            Self::Junie => "junie",
            Self::CopilotCli => "copilot-cli",
            Self::Droid => "droid",
            Self::Continue => "continue",
            Self::LmStudio => "lm-studio",
        }
    }

    /// The client's MCP config file.
    #[must_use]
    pub fn config_path(self, home: &Path) -> PathBuf {
        let xdg = config_home(home);
        match self {
            Self::Cursor => home.join(".cursor/mcp.json"),
            Self::Windsurf => home.join(".codeium/windsurf/mcp_config.json"),
            Self::Vscode => vscode_user_dir(home).join("mcp.json"),
            Self::Codex => codex_home(home).join("config.toml"),
            Self::GeminiCli => home.join(".gemini/settings.json"),
            Self::Antigravity => home.join(".gemini/config/mcp_config.json"),
            Self::ClaudeDesktop => claude_desktop_dir(home).join("claude_desktop_config.json"),
            Self::Zed if cfg!(windows) => app_data_dir(home).join("Zed/settings.json"),
            Self::Zed => xdg.join("zed/settings.json"),
            Self::Cline => self
                .install_dir(home)
                .join("settings/cline_mcp_settings.json"),
            Self::RooCode | Self::KiloCode => {
                self.install_dir(home).join("settings/mcp_settings.json")
            }
            Self::Amp => xdg.join("amp/settings.json"),
            Self::QwenCode => home.join(".qwen/settings.json"),
            Self::Crush => xdg.join("crush/crush.json"),
            Self::Kiro => kiro_home(home).join("settings/mcp.json"),
            Self::Junie => home.join(".junie/mcp/mcp.json"),
            Self::CopilotCli => home.join(".copilot/mcp-config.json"),
            Self::Droid => home.join(".factory/mcp.json"),
            Self::Continue => home.join(".continue/mcpServers/saispace.json"),
            Self::LmStudio => home.join(".lmstudio/mcp.json"),
        }
    }

    /// Directory whose presence means the client is installed.
    #[must_use]
    pub fn install_dir(self, home: &Path) -> PathBuf {
        let global_storage =
            |extension: &str| vscode_user_dir(home).join("globalStorage").join(extension);
        match self {
            Self::Vscode => vscode_user_dir(home),
            Self::Codex => codex_home(home),
            Self::ClaudeDesktop => claude_desktop_dir(home),
            Self::Cline => global_storage("saoudrizwan.claude-dev"),
            Self::RooCode => global_storage("rooveterinaryinc.roo-cline"),
            Self::KiloCode => global_storage("kilocode.kilo-code"),
            Self::Kiro => kiro_home(home),
            Self::Junie => home.join(".junie"),
            Self::Continue => home.join(".continue"),
            _ => self
                .config_path(home)
                .parent()
                .map_or_else(|| home.to_path_buf(), Path::to_path_buf),
        }
    }

    /// Key holding the servers map.
    #[must_use]
    pub fn servers_key(self) -> &'static str {
        match self {
            Self::Vscode => "servers",
            Self::Zed => "context_servers",
            Self::Crush => "mcp",
            Self::Amp => "amp.mcpServers",
            _ => "mcpServers",
        }
    }

    #[must_use]
    pub fn transport(self) -> Transport {
        match self {
            Self::Vscode | Self::Crush | Self::Droid => Transport::Stdio,
            Self::CopilotCli => Transport::CopilotLocal,
            _ => Transport::Implicit,
        }
    }

    /// Whether the client's config has an active saispace server entry.
    #[must_use]
    pub fn is_wired(self, home: &Path) -> bool {
        let Ok(text) = std::fs::read_to_string(self.config_path(home)) else {
            return false;
        };
        match self.format() {
            ConfigFormat::Toml => text
                .lines()
                .any(|line| line.trim() == "[mcp_servers.saispace]"),
            ConfigFormat::Json => serde_json::from_str::<serde_json::Value>(&text)
                .or_else(|_| serde_json::from_str(&strip_jsonc(&text)))
                .is_ok_and(|root| root[self.servers_key()].get("saispace").is_some()),
        }
    }

    #[must_use]
    pub fn format(self) -> ConfigFormat {
        if self == Self::Codex {
            ConfigFormat::Toml
        } else {
            ConfigFormat::Json
        }
    }
}

fn env_dir(var: &str) -> Option<PathBuf> {
    std::env::var_os(var)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

fn config_home(home: &Path) -> PathBuf {
    env_dir("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config"))
}

fn codex_home(home: &Path) -> PathBuf {
    env_dir("CODEX_HOME").unwrap_or_else(|| home.join(".codex"))
}

fn kiro_home(home: &Path) -> PathBuf {
    env_dir("KIRO_HOME").unwrap_or_else(|| home.join(".kiro"))
}

fn app_data_dir(home: &Path) -> PathBuf {
    if cfg!(target_os = "macos") {
        home.join("Library/Application Support")
    } else if cfg!(windows) {
        env_dir("APPDATA").unwrap_or_else(|| home.join("AppData/Roaming"))
    } else {
        config_home(home)
    }
}

fn vscode_user_dir(home: &Path) -> PathBuf {
    app_data_dir(home).join("Code/User")
}

fn claude_desktop_dir(home: &Path) -> PathBuf {
    app_data_dir(home).join("Claude")
}

/// `text` with `//` and `/* */` comments turned into a space (so the tokens
/// around them never merge) and trailing commas dropped, leaving string
/// contents untouched.
#[must_use]
pub fn strip_jsonc(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                out.push(c);
                while let Some(s) = chars.next() {
                    out.push(s);
                    match s {
                        '\\' => out.extend(chars.next()),
                        '"' => break,
                        _ => {}
                    }
                }
            }
            '/' if chars.peek() == Some(&'/') => while chars.next_if(|&n| n != '\n').is_some() {},
            '/' if chars.peek() == Some(&'*') => {
                chars.next();
                let mut previous = ' ';
                for n in chars.by_ref() {
                    if previous == '*' && n == '/' {
                        break;
                    }
                    previous = n;
                }
                out.push(' ');
            }
            ']' | '}' => {
                let kept = out.trim_end().len();
                if out[..kept].ends_with(',') {
                    out.truncate(kept - 1);
                }
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comments_never_join_tokens() {
        let text = r#"{"tab_size":1/* note */0}"#;
        assert!(serde_json::from_str::<serde_json::Value>(&strip_jsonc(text)).is_err());
    }

    #[test]
    fn a_comment_naming_the_server_is_not_a_connection() {
        let home = tempfile::tempdir().expect("tempdir");
        let path = McpClient::Cursor.config_path(home.path());
        std::fs::create_dir_all(path.parent().expect("parent")).expect("dir");
        std::fs::write(&path, "// saispace-mcp removed\n{\"mcpServers\": {},}\n").expect("seed");
        assert!(!McpClient::Cursor.is_wired(home.path()));
        std::fs::write(
            &path,
            r#"{"mcpServers": {"saispace": {"command": "saispace-mcp"}}}"#,
        )
        .expect("seed");
        assert!(McpClient::Cursor.is_wired(home.path()));
    }
}
