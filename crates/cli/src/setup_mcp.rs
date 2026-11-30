//! `sai setup <client>`: registers the saispace MCP server in each client's
//! own config file. Idempotent, backs the file up once (`.bak`) and leaves
//! every other server untouched.

use crate::setup::{json_step, read_settings_object};
use crate::setup_plan::Step;
use crate::{CliError, CliResult};
use serde_json::{Map, Value, json};
use std::fs;
use std::path::Path;

const SERVER: &str = "saispace";

pub use saispace_core::mcp_clients::McpClient as Client;
use saispace_core::mcp_clients::{ConfigFormat, Transport};

/// `saispace-mcp` next to the running `sai` when present (GUI apps often
/// lack the shell's PATH), else the bare name.
#[must_use]
pub fn server_command() -> String {
    std::env::current_exe()
        .ok()
        .map(|exe| exe.with_file_name(format!("saispace-mcp{}", std::env::consts::EXE_SUFFIX)))
        .filter(|p| p.is_file())
        .map_or_else(
            || "saispace-mcp".to_string(),
            |p| p.to_string_lossy().into_owned(),
        )
}

fn json_entry(client: Client, command: &str) -> Value {
    let mut entry = json!({
        "command": command,
        "args": [],
        "env": { "SAISPACE_AGENT_NAME": client.agent_name() },
    });
    match client.transport() {
        Transport::Implicit => {}
        Transport::Stdio => entry["type"] = json!("stdio"),
        Transport::CopilotLocal => {
            entry["type"] = json!("local");
            entry["tools"] = json!(["*"]);
        }
    }
    entry
}

fn toml_block(command: &str) -> String {
    let quoted = |s: &str| serde_json::to_string(s).unwrap_or_default();
    format!(
        "[mcp_servers.{SERVER}]\ncommand = {}\nargs = []\nenv = {{ SAISPACE_AGENT_NAME = \"codex\" }}\n",
        quoted(command)
    )
}

/// `text` without the `[mcp_servers.saispace]` table (and its subtables).
fn without_toml_block(text: &str) -> String {
    let header = format!("[mcp_servers.{SERVER}]");
    let sub = format!("[mcp_servers.{SERVER}.");
    let mut out = String::new();
    let mut skipping = false;
    for line in text.split_inclusive('\n') {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            skipping = trimmed == header || trimmed.starts_with(&sub);
        }
        if !skipping {
            out.push_str(line);
        }
    }
    out
}

#[cfg(test)]
/// Adds or refreshes the entry. Returns whether the file changed.
///
/// # Errors
///
/// Returns an error if the file is not valid JSON/an object or cannot be written.
pub fn install(client: Client, path: &Path, command: &str) -> CliResult<bool> {
    let steps = plan_install(client, path, command)?;
    crate::setup_plan::execute(&steps)?;
    Ok(!steps.is_empty())
}

#[cfg(test)]
/// Removes the entry. Returns whether it was there.
///
/// # Errors
///
/// Returns an error if the file cannot be read or written.
pub fn uninstall(client: Client, path: &Path) -> CliResult<bool> {
    let steps = plan_uninstall(client, path)?;
    crate::setup_plan::execute(&steps)?;
    Ok(!steps.is_empty())
}

/// The change [`install`] makes, without touching the disk.
///
/// # Errors
///
/// Returns an error if the file is not valid JSON/an object or cannot be read.
pub(crate) fn plan_install(client: Client, path: &Path, command: &str) -> CliResult<Vec<Step>> {
    if client.format() == ConfigFormat::Toml {
        // Only a missing file counts as empty: any other read error must not
        // end with the user's config replaced by the saispace block alone.
        let current = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(err) => return Err(err.into()),
        };
        let stripped = without_toml_block(&current);
        let mut next = stripped.trim_end().to_string();
        if !next.is_empty() {
            next.push_str("\n\n");
        }
        next.push_str(&toml_block(command));
        if next == current {
            return Ok(Vec::new());
        }
        let verb = if stripped == current {
            "adds"
        } else {
            "updates"
        };
        return Ok(vec![
            Step::write(path, next, format!("{verb} [mcp_servers.{SERVER}]")).with_backup_of(path),
        ]);
    }
    let mut root = read_settings_object(path)?;
    let entry = json_entry(client, command);
    let key = client.servers_key();
    let obj = root
        .as_object_mut()
        .ok_or_else(|| CliError::Usage(format!("{} is not a JSON object", path.display())))?;
    let servers = obj.entry(key).or_insert_with(|| Value::Object(Map::new()));
    let servers = servers
        .as_object_mut()
        .ok_or_else(|| CliError::Usage(format!("{}: «{key}» is not an object", path.display())))?;
    let verb = match servers.get(SERVER) {
        Some(current) if current == &entry => return Ok(Vec::new()),
        Some(_) => "updates",
        None => "adds",
    };
    servers.insert(SERVER.to_string(), entry);
    Ok(vec![json_step(
        path,
        &root,
        format!("{verb} {key}.{SERVER}"),
    )?])
}

/// The change [`uninstall`] makes, without touching the disk.
///
/// # Errors
///
/// Returns an error if the file cannot be read or parsed.
pub(crate) fn plan_uninstall(client: Client, path: &Path) -> CliResult<Vec<Step>> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    if client.format() == ConfigFormat::Toml {
        let current = fs::read_to_string(path)?;
        let stripped = without_toml_block(&current);
        if stripped == current {
            return Ok(Vec::new());
        }
        // Drop the blank line `install` put before the block.
        let next = match stripped.strip_suffix("\n\n") {
            Some(rest) => format!("{rest}\n"),
            None => stripped,
        };
        return Ok(vec![
            Step::write(path, next, format!("removes [mcp_servers.{SERVER}]")).with_backup_of(path),
        ]);
    }
    let mut root = read_settings_object(path)?;
    let key = client.servers_key();
    let Some(servers) = root.get_mut(key).and_then(Value::as_object_mut) else {
        return Ok(Vec::new());
    };
    if servers.remove(SERVER).is_none() {
        return Ok(Vec::new());
    }
    if servers.is_empty()
        && let Some(obj) = root.as_object_mut()
    {
        obj.remove(key);
    }
    Ok(vec![json_step(
        path,
        &root,
        format!("removes {key}.{SERVER}"),
    )?])
}

/// Snippets to paste into any other MCP client.
#[must_use]
pub fn manual(command: &str) -> String {
    let json = serde_json::to_string_pretty(&json!({
        "mcpServers": { SERVER: {
            "command": command,
            "args": [],
            "env": { "SAISPACE_AGENT_NAME": "<your-client>" },
        }}
    }))
    .unwrap_or_default();
    format!(
        "JSON (Cursor, Windsurf, Claude Desktop, Gemini and most others):\n{json}\n\nTOML (Codex):\n{}",
        toml_block(command)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_clients_keep_other_servers_and_are_idempotent() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("mcp.json");
        fs::write(
            &path,
            r#"{"mcpServers":{"otro":{"command":"x"}},"theme":"dark"}"#,
        )
        .expect("seed");
        assert!(install(Client::Cursor, &path, "saispace-mcp").expect("install"));
        assert!(!install(Client::Cursor, &path, "saispace-mcp").expect("again"));
        let v: Value =
            serde_json::from_str(&fs::read_to_string(&path).expect("read")).expect("json");
        assert_eq!(v["mcpServers"]["otro"]["command"], "x");
        assert_eq!(
            v["mcpServers"]["saispace"]["env"]["SAISPACE_AGENT_NAME"],
            "cursor"
        );
        assert_eq!(v["theme"], "dark");
        assert!(dir.path().join("mcp.json.bak").exists());
        assert!(uninstall(Client::Cursor, &path).expect("uninstall"));
        let v: Value =
            serde_json::from_str(&fs::read_to_string(&path).expect("read")).expect("json");
        assert!(v["mcpServers"].get("saispace").is_none());

        let vscode = dir.path().join("vscode.json");
        install(Client::Vscode, &vscode, "saispace-mcp").expect("vscode");
        let v: Value =
            serde_json::from_str(&fs::read_to_string(&vscode).expect("read")).expect("json");
        assert_eq!(v["servers"]["saispace"]["type"], "stdio");
    }

    #[test]
    fn each_client_writes_its_own_key_and_transport() {
        let dir = tempfile::tempdir().expect("tempdir");
        let read = |path: &Path| -> Value {
            serde_json::from_str(&fs::read_to_string(path).expect("read")).expect("json")
        };
        let cases = [
            (Client::Zed, "context_servers", None),
            (Client::Crush, "mcp", Some("stdio")),
            (Client::Amp, "amp.mcpServers", None),
            (Client::CopilotCli, "mcpServers", Some("local")),
            (Client::Droid, "mcpServers", Some("stdio")),
            (Client::Kiro, "mcpServers", None),
        ];
        for (client, key, transport) in cases {
            let path = dir.path().join(format!("{}.json", client.agent_name()));
            install(client, &path, "saispace-mcp").expect("install");
            let entry = &read(&path)[key]["saispace"];
            assert_eq!(entry["command"], "saispace-mcp", "{}", client.label());
            assert_eq!(entry["type"].as_str(), transport, "{}", client.label());
        }
        let copilot = read(&dir.path().join("copilot-cli.json"));
        assert_eq!(copilot["mcpServers"]["saispace"]["tools"][0], "*");
    }

    #[test]
    fn commented_settings_are_read_and_rewritten_as_json() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("settings.json");
        fs::write(
            &path,
            "// Zed settings\n{\n  /* theme */ \"theme\": \"One // Dark\",\n  \"vim_mode\": true,\n}\n",
        )
        .expect("seed");
        assert!(install(Client::Zed, &path, "saispace-mcp").expect("install"));
        let v: Value =
            serde_json::from_str(&fs::read_to_string(&path).expect("read")).expect("json");
        assert_eq!(v["theme"], "One // Dark");
        assert_eq!(v["vim_mode"], true);
        assert_eq!(v["context_servers"]["saispace"]["command"], "saispace-mcp");
    }

    #[test]
    fn codex_toml_block_replaces_itself_and_keeps_the_rest() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("config.toml");
        let seed = "model = \"o3\"\n\n[mcp_servers.saispace]\ncommand = \"viejo\"\n\n[mcp_servers.saispace.env]\nA = \"1\"\n\n[mcp_servers.otro]\ncommand = \"x\"\n";
        fs::write(&path, seed).expect("seed");
        assert!(install(Client::Codex, &path, "/bin/saispace-mcp").expect("install"));
        assert!(!install(Client::Codex, &path, "/bin/saispace-mcp").expect("again"));
        let text = fs::read_to_string(&path).expect("read");
        assert_eq!(text.matches("[mcp_servers.saispace]").count(), 1, "{text}");
        assert!(!text.contains("viejo") && !text.contains("[mcp_servers.saispace.env]"));
        assert!(text.contains("model = \"o3\"") && text.contains("[mcp_servers.otro]"));
        text.parse::<toml::Table>().expect("valid toml");
        assert!(uninstall(Client::Codex, &path).expect("uninstall"));
        assert!(
            !fs::read_to_string(&path)
                .expect("read")
                .contains("saispace")
        );
    }
}
