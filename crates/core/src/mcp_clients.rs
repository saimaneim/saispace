//! Agents that take saispace through their own MCP config file: where that
//! file lives, which key holds the servers and what an entry looks like.
//! `sai setup <client>` writes it and `sai doctor` checks it.

use std::path::{Path, PathBuf};

/// Name the server uses in every client's config.
pub const SERVER_NAME: &str = "saispace";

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
    Droid,
    Continue,
    LmStudio,
    Hermes,
    Openclaw,
    DeepseekHarness,
    Devin,
    Pi,
    Manus,
    Grok,
}

/// How a client spells the server's transport, when it asks for one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transport {
    Implicit,
    Stdio,
}

/// The file format the client's config uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigFormat {
    Json,
    /// Codex and Grok: a `[mcp_servers.<name>]` table in `config.toml`.
    Toml,
    /// Hermes: an `mcp_servers` mapping in `config.yaml`.
    YamlMap,
    /// `DeepSeek Harness`: a list of `- insert:` rows in `cordis.patch.yml`.
    YamlPatch,
}

impl McpClient {
    pub const ALL: [Self; 26] = [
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
        Self::Droid,
        Self::Continue,
        Self::LmStudio,
        Self::Hermes,
        Self::Openclaw,
        Self::DeepseekHarness,
        Self::Devin,
        Self::Pi,
        Self::Manus,
        Self::Grok,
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
            Self::Droid => "Factory Droid",
            Self::Continue => "Continue",
            Self::LmStudio => "LM Studio",
            Self::Hermes => "Hermes",
            Self::Openclaw => "OpenClaw",
            Self::DeepseekHarness => "DeepSeek Harness",
            Self::Devin => "Devin",
            Self::Pi => "Pi",
            Self::Manus => "Manus",
            Self::Grok => "Grok",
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
            Self::Droid => "droid",
            Self::Continue => "continue",
            Self::LmStudio => "lm-studio",
            Self::Hermes => "hermes",
            Self::Openclaw => "openclaw",
            Self::DeepseekHarness => "deepseek-harness",
            Self::Devin => "devin",
            Self::Pi => "pi",
            Self::Manus => "manus",
            Self::Grok => "grok",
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
            Self::Droid => home.join(".factory/mcp.json"),
            Self::Continue => home.join(".continue/mcpServers/saispace.json"),
            Self::LmStudio => home.join(".lmstudio/mcp.json"),
            Self::Hermes => agent_home(home, "HERMES_HOME", ".hermes").join("config.yaml"),
            Self::Openclaw => env_dir("OPENCLAW_CONFIG_PATH").unwrap_or_else(|| {
                agent_home(home, "OPENCLAW_HOME", ".openclaw").join("openclaw.json")
            }),
            Self::DeepseekHarness => agent_home(home, "DSH_HOME", ".dsh").join("cordis.patch.yml"),
            Self::Devin if cfg!(windows) => app_data_dir(home).join("devin/mcp_config.json"),
            Self::Devin => config_home(home).join("devin/mcp_config.json"),
            Self::Pi => agent_home(home, "PI_CODING_AGENT_DIR", ".pi/agent").join("mcp.json"),
            Self::Manus => agent_home(home, "MANUS_HOME", ".manus").join("mcp.json"),
            Self::Grok => agent_home(home, "GROK_HOME", ".grok").join("config.toml"),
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
            Self::Openclaw => "mcp.servers",
            _ => "mcpServers",
        }
    }

    /// Where the servers map lives. One part is a literal key (Amp really
    /// spells it `amp.mcpServers`); several nest (`mcp.servers`).
    #[must_use]
    pub fn servers_path(self) -> Vec<&'static str> {
        match self {
            Self::Openclaw => vec!["mcp", "servers"],
            _ => vec![self.servers_key()],
        }
    }

    #[must_use]
    pub fn transport(self) -> Transport {
        match self {
            Self::Vscode | Self::Crush | Self::Droid => Transport::Stdio,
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
            ConfigFormat::YamlMap => yaml_map_has_server(&text, SERVER_NAME),
            ConfigFormat::YamlPatch => {
                text.contains("id: mcp-saispace") && text.contains("serverName: saispace")
            }
            ConfigFormat::Json => {
                let root = serde_json::from_str::<serde_json::Value>(&text)
                    .or_else(|_| serde_json::from_str(&strip_jsonc(&text)));
                root.is_ok_and(|root| {
                    self.servers_path()
                        .iter()
                        .try_fold(&root, |value, part| value.get(part))
                        .is_some_and(|servers| servers.get(SERVER_NAME).is_some())
                })
            }
        }
    }

    #[must_use]
    pub fn format(self) -> ConfigFormat {
        match self {
            Self::Codex | Self::Grok => ConfigFormat::Toml,
            Self::Hermes => ConfigFormat::YamlMap,
            Self::DeepseekHarness => ConfigFormat::YamlPatch,
            _ => ConfigFormat::Json,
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

/// Home of an agent whose config dir can be moved with its own env var.
fn agent_home(home: &Path, var: &str, folder: &str) -> PathBuf {
    env_dir(var).unwrap_or_else(|| home.join(folder))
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

/// The key of a YAML line, with its indentation: `key:` and `"key": # note`
/// both give `key`. `- ` list markers are skipped.
#[must_use]
pub fn yaml_key(line: &str) -> Option<(usize, &str)> {
    let indent = line.len() - line.trim_start().len();
    let rest = line.trim_start();
    if rest.is_empty() || rest.starts_with('#') {
        return None;
    }
    let rest = rest.strip_prefix("- ").unwrap_or(rest);
    let (key, _) = rest.split_once(':')?;
    Some((indent, key.trim().trim_matches(|c| c == '"' || c == '\'')))
}

/// Whether the file has a top-level `mcp_servers:` mapping.
#[must_use]
pub fn yaml_has_top_level(text: &str, key: &str) -> bool {
    text.lines().any(|line| yaml_key(line) == Some((0, key)))
}

/// Whether a YAML `mcp_servers:` mapping holds a row for `name`. The child
/// indentation comes from the first child, so two or four spaces both work.
#[must_use]
pub fn yaml_map_has_server(text: &str, name: &str) -> bool {
    let mut child_indent: Option<usize> = None;
    let mut inside = false;
    for line in text.lines() {
        match yaml_key(line) {
            Some((0, "mcp_servers")) => {
                inside = true;
                child_indent = None;
            }
            Some((indent, key)) if inside && indent > 0 => {
                let expected = *child_indent.get_or_insert(indent);
                if indent == expected && key == name {
                    return true;
                }
            }
            Some((0, _)) => inside = false,
            _ => {}
        }
    }
    false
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
    fn newer_agents_write_where_their_client_reads() {
        let overrides = [
            "HERMES_HOME",
            "OPENCLAW_CONFIG_PATH",
            "OPENCLAW_HOME",
            "DSH_HOME",
            "PI_CODING_AGENT_DIR",
            "MANUS_HOME",
            "GROK_HOME",
            "XDG_CONFIG_HOME",
            "APPDATA",
        ];
        if overrides.iter().any(|var| std::env::var_os(var).is_some()) {
            // A developer's own override legitimately moves these files.
            return;
        }
        let home = tempfile::tempdir().expect("tempdir");
        for (client, relative) in [
            (McpClient::Hermes, ".hermes/config.yaml"),
            (McpClient::Openclaw, ".openclaw/openclaw.json"),
            (McpClient::DeepseekHarness, ".dsh/cordis.patch.yml"),
            (McpClient::Devin, ".config/devin/mcp_config.json"),
            (McpClient::Pi, ".pi/agent/mcp.json"),
            (McpClient::Manus, ".manus/mcp.json"),
            (McpClient::Grok, ".grok/config.toml"),
        ] {
            assert_eq!(
                client.config_path(home.path()),
                home.path().join(relative),
                "{}",
                client.agent_name()
            );
        }
    }

    #[test]
    fn wiring_checks_match_where_setup_writes() {
        let overrides = [
            "HERMES_HOME",
            "OPENCLAW_CONFIG_PATH",
            "OPENCLAW_HOME",
            "DSH_HOME",
            "GROK_HOME",
            "XDG_CONFIG_HOME",
            "APPDATA",
        ];
        if overrides.iter().any(|var| std::env::var_os(var).is_some()) {
            return;
        }
        let home = tempfile::tempdir().expect("tempdir");
        let write = |relative: &str, body: &str| {
            let path = home.path().join(relative);
            std::fs::create_dir_all(path.parent().expect("parent")).expect("dir");
            std::fs::write(path, body).expect("write");
        };
        write(
            ".config/amp/settings.json",
            r#"{"amp.mcpServers": {"saispace": {"command": "saispace-mcp"}}}"#,
        );
        assert!(McpClient::Amp.is_wired(home.path()), "amp literal key");
        write(
            ".openclaw/openclaw.json",
            r#"{"mcp": {"servers": {"saispace": {"command": "saispace-mcp"}}}}"#,
        );
        assert!(McpClient::Openclaw.is_wired(home.path()), "nested key");
        write(
            ".hermes/config.yaml",
            "mcp_servers:\n  saispace:\n    command: saispace-mcp\n",
        );
        assert!(McpClient::Hermes.is_wired(home.path()), "yaml map");
        write(
            ".dsh/cordis.patch.yml",
            "- insert:\n    - id: mcp-saispace\n      name: x\n      config:\n        serverName: saispace\n",
        );
        assert!(
            McpClient::DeepseekHarness.is_wired(home.path()),
            "patch row"
        );
        write(
            ".grok/config.toml",
            "[mcp_servers.saispace]\ncommand = \"saispace-mcp\"\n",
        );
        assert!(McpClient::Grok.is_wired(home.path()), "toml table");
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
