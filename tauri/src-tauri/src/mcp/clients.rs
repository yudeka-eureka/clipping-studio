//! AI apps that connected to the MCP server, by the name they send in `initialize`
//! (`clientInfo`), so Settings can say which app actually uses Clipping Studio.
//! The `--mcp` process writes; the app reads (same SQLite database).

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::AppResult;
use crate::mcp::register::McpTarget;
use crate::storage::sqlite::Db;

const KEY: &str = "mcp_clients";
const MAX_CLIENTS: usize = 12;
const MAX_LEN: usize = 60;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct McpClient {
    /// `clientInfo.name`, e.g. `claude-ai`, `codex-mcp-client`.
    pub name: String,
    /// `clientInfo.title` when the app sends one (a display name).
    pub title: Option<String>,
    pub version: Option<String>,
    /// Unix seconds of the last `initialize`.
    pub last_seen: f64,
    /// The app in Settings → MCP this client is, when it is one of them.
    #[serde(default)]
    pub target: Option<McpTarget>,
    /// What Settings calls it (`display_name`), filled in when listed.
    #[serde(default)]
    pub label: String,
}

impl McpClient {
    /// What to call the app: its title, else a known name, else what it sent.
    pub fn display_name(&self) -> String {
        if let Some(title) = &self.title {
            return title.clone();
        }
        match self.target {
            Some(target) if self.name == "claude-ai" => target.label().to_string(),
            _ => self.name.clone(),
        }
    }
}

fn clean(raw: Option<&Value>) -> Option<String> {
    let text: String = raw?.as_str()?.chars().filter(|c| !c.is_control()).take(MAX_LEN).collect();
    let text = text.trim().to_string();
    (!text.is_empty()).then_some(text)
}

/// Which of the one-click targets a client is. Claude Desktop calls itself `claude-ai`; Claude
/// Code (`claude-code`) is a different app and stays unmatched.
pub fn target_for(name: &str, title: Option<&str>) -> Option<McpTarget> {
    let name = name.to_lowercase();
    let title = title.unwrap_or("").to_lowercase();
    let either = |needle: &str| name.contains(needle) || title.contains(needle);
    if name == "claude-ai" || either("claude desktop") {
        Some(McpTarget::ClaudeDesktop)
    } else if either("codex") {
        Some(McpTarget::Codex)
    } else if either("antigravity") {
        Some(McpTarget::Antigravity)
    } else {
        None
    }
}

/// Every app that connected, most recent first.
pub fn list(db: &Db) -> Vec<McpClient> {
    let mut clients: Vec<McpClient> = db
        .get_setting(KEY)
        .ok()
        .flatten()
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default();
    for client in &mut clients {
        client.target = target_for(&client.name, client.title.as_deref());
        client.label = client.display_name();
    }
    clients.sort_by(|a, b| b.last_seen.total_cmp(&a.last_seen));
    clients
}

/// Record the `clientInfo` of an `initialize` request. Nameless clients are not recorded.
pub fn remember(db: &Db, client_info: Option<&Value>, now: f64) -> AppResult<Option<McpClient>> {
    let Some(info) = client_info else { return Ok(None) };
    let Some(name) = clean(info.get("name")) else { return Ok(None) };
    let title = clean(info.get("title"));
    let mut client = McpClient {
        target: target_for(&name, title.as_deref()),
        name,
        title,
        version: clean(info.get("version")),
        last_seen: now,
        label: String::new(),
    };
    client.label = client.display_name();
    let mut clients = list(db);
    clients.retain(|c| c.name != client.name);
    clients.insert(0, client.clone());
    clients.truncate(MAX_CLIENTS);
    db.set_setting(KEY, &serde_json::to_value(&clients)?)?;
    Ok(Some(client))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn known_apps_are_matched_by_the_name_they_send() {
        assert_eq!(target_for("claude-ai", None), Some(McpTarget::ClaudeDesktop));
        assert_eq!(target_for("codex-mcp-client", Some("Codex")), Some(McpTarget::Codex));
        assert_eq!(target_for("antigravity", None), Some(McpTarget::Antigravity));
        assert_eq!(target_for("claude-code", None), None, "Claude Code is not Claude Desktop");
        assert_eq!(target_for("cursor-vscode", None), None);
    }

    #[test]
    fn remembers_each_app_once_newest_first() {
        let db = Db::open_in_memory().unwrap();
        remember(&db, Some(&json!({ "name": "claude-ai", "version": "0.1.0" })), 100.0).unwrap();
        remember(&db, Some(&json!({ "name": "cursor-vscode", "version": "1.0.0" })), 200.0).unwrap();
        remember(&db, Some(&json!({ "name": "claude-ai", "version": "0.2.0" })), 300.0).unwrap();
        let clients = list(&db);
        assert_eq!(clients.len(), 2);
        assert_eq!(clients[0].name, "claude-ai");
        assert_eq!(clients[0].version.as_deref(), Some("0.2.0"));
        assert_eq!(clients[0].target, Some(McpTarget::ClaudeDesktop));
        assert_eq!(clients[0].label, "Claude Desktop");
        assert_eq!(clients[1].display_name(), "cursor-vscode");
    }

    #[test]
    fn ignores_nameless_clients_and_trims_what_they_send() {
        let db = Db::open_in_memory().unwrap();
        assert!(remember(&db, None, 1.0).unwrap().is_none());
        assert!(remember(&db, Some(&json!({ "version": "1" })), 1.0).unwrap().is_none());
        let long = "x".repeat(500);
        let got = remember(&db, Some(&json!({ "name": format!("app\n{long}"), "title": "  " })), 1.0).unwrap().unwrap();
        assert_eq!(got.name.chars().count(), MAX_LEN);
        assert!(!got.name.contains('\n'));
        assert_eq!(got.title, None);
        for i in 0..20 {
            remember(&db, Some(&json!({ "name": format!("app{i}") })), 10.0 + f64::from(i)).unwrap();
        }
        assert_eq!(list(&db).len(), MAX_CLIENTS);
    }
}
