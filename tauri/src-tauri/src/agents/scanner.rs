//! Finds installed agent CLIs and GUI apps without starting a login flow.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Serialize;

use crate::agents::{AgentId, AgentInfo, AgentSpec, AgentStatus, ModelOption};
use crate::mcp::clients::{self, McpClient};
use crate::mcp::register::{self, McpTarget, ServerCommand, TargetStatus};
use crate::storage::sqlite::Db;
use crate::sys::{env_path, process};

const VERSION_TIMEOUT: Duration = Duration::from_secs(4);
const HELP_TIMEOUT: Duration = Duration::from_secs(6);
const MODELS_TIMEOUT: Duration = Duration::from_secs(12);

#[derive(Debug, Clone, Serialize)]
pub struct ScanReport {
    pub agents: Vec<AgentInfo>,
    pub mcp_targets: Vec<TargetStatus>,
    /// What GUI apps should launch (shown for manual setup).
    pub mcp_server: Option<ServerCommand>,
    /// Apps that connected over MCP, by the name they reported, most recent first.
    pub mcp_clients: Vec<McpClient>,
    pub scanned_at: f64,
}

fn home() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from("."))
}

/// Places installers put binaries that are often missing from a GUI app's PATH.
fn companion_binaries(id: AgentId) -> Vec<PathBuf> {
    let h = home();
    let exe = |p: PathBuf| if cfg!(windows) { p.with_extension("exe") } else { p };
    match id {
        AgentId::Claude => {
            let mut found = vec![exe(h.join(".claude/local/claude"))];
            // Native installer keeps one file per version: ~/.local/share/claude/versions/2.1.340
            if let Ok(entries) = std::fs::read_dir(h.join(".local/share/claude/versions")) {
                let mut versions: Vec<PathBuf> = entries.flatten().map(|e| e.path()).filter(|p| p.is_file()).collect();
                versions.sort_by_key(|p| version_key(p.file_name().and_then(|n| n.to_str()).unwrap_or("")));
                found.extend(versions.into_iter().rev());
            }
            found
        }
        AgentId::Agy => vec![exe(h.join(".gemini/antigravity-cli/bin/agy"))],
        AgentId::Codex => vec![exe(h.join(".codex/bin/codex"))],
        AgentId::Gemini => vec![],
    }
}

/// `2.1.340` -> [2, 1, 340] for numeric sorting.
fn version_key(name: &str) -> Vec<u64> {
    name.split(|c: char| !c.is_ascii_digit()).filter_map(|p| p.parse().ok()).collect()
}

pub fn find_binary(spec: &AgentSpec) -> Option<PathBuf> {
    spec.binaries
        .iter()
        .find_map(|name| env_path::which(name))
        .or_else(|| companion_binaries(spec.id).into_iter().find(|p| p.is_file()))
}

/// Login markers: files the tool writes after sign-in. Only existence is checked, never contents.
pub fn logged_in(id: AgentId) -> bool {
    let h = home();
    let env_set = |names: &[&str]| names.iter().any(|n| std::env::var_os(n).is_some_and(|v| !v.is_empty()));
    match id {
        AgentId::Claude => {
            h.join(".claude/.credentials.json").is_file()
                || h.join(".claude.json").is_file()
                || env_set(&["ANTHROPIC_API_KEY", "CLAUDE_CODE_OAUTH_TOKEN"])
        }
        AgentId::Agy => {
            h.join(".gemini/antigravity-cli/antigravity-oauth-token").is_file()
                || h.join(".gemini/antigravity-oauth-token").is_file()
        }
        AgentId::Codex => register::codex_home().join("auth.json").is_file() || env_set(&["OPENAI_API_KEY", "CODEX_API_KEY"]),
        AgentId::Gemini => {
            h.join(".gemini/oauth_creds.json").is_file()
                || h.join(".gemini/google_accounts.json").is_file()
                || env_set(&["GEMINI_API_KEY", "GOOGLE_API_KEY", "GOOGLE_GENAI_USE_VERTEXAI"])
        }
    }
}

async fn run_text(bin: &Path, args: &[&str], timeout: Duration) -> Option<String> {
    let mut cmd = process::command(bin);
    cmd.args(args).env("NO_COLOR", "1");
    let out = process::run_output(&mut cmd, timeout, None).await.ok()?;
    let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
    if text.trim().is_empty() {
        text = String::from_utf8_lossy(&out.stderr).into_owned();
    }
    (out.status.success() || !text.trim().is_empty()).then_some(text)
}

/// First thing that looks like a version number (`2.1.340 (Claude Code)` -> `2.1.340`).
pub fn parse_version(text: &str) -> Option<String> {
    let re = regex::Regex::new(r"\d+\.\d+(?:\.\d+)?(?:[-+][0-9A-Za-z.\-]+)?").ok()?;
    re.find(text).map(|m| m.as_str().to_string())
}

/// Which of `flags` appear in a help text. `"dontAsk"` style values are matched as words too.
pub fn parse_features(help: &str, flags: &[&str]) -> Vec<String> {
    flags
        .iter()
        .filter(|flag| {
            help.match_indices(*flag).any(|(i, _)| {
                let after = help[i + flag.len()..].chars().next();
                !after.is_some_and(|c| c.is_ascii_alphanumeric() || c == '-')
            })
        })
        .map(|f| f.to_string())
        .collect()
}

/// `agy models` prints `id<TAB>label` lines after a "Fetching..." banner.
pub fn parse_agy_models(text: &str) -> Vec<ModelOption> {
    text.lines()
        .filter_map(|line| {
            let (id, label) = line.split_once('\t')?;
            let id = id.trim();
            let valid = !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || "-_.:/".contains(c));
            valid.then(|| ModelOption { id: id.into(), label: label.trim().into() })
        })
        .collect()
}

async fn probe(spec: &'static AgentSpec, server: Option<&ServerCommand>) -> AgentInfo {
    let gui = spec.gui.map(|target| register::status(target, server));
    let cli = find_binary(spec);
    let (version, features, mut models) = match &cli {
        Some(bin) => {
            let models_fut = async {
                match spec.id {
                    AgentId::Agy => run_text(bin, &["models"], MODELS_TIMEOUT).await.map(|t| parse_agy_models(&t)),
                    _ => None,
                }
            };
            let (version, help, models) = tokio::join!(
                run_text(bin, &["--version"], VERSION_TIMEOUT),
                run_text(bin, spec.help_args, HELP_TIMEOUT),
                models_fut,
            );
            (
                version.as_deref().and_then(parse_version),
                help.map(|h| parse_features(&h, spec.feature_flags)).unwrap_or_default(),
                models.unwrap_or_default(),
            )
        }
        None => (None, Vec::new(), Vec::new()),
    };
    if models.is_empty() {
        models = spec.model_presets.iter().map(|(id, label)| ModelOption { id: (*id).into(), label: (*label).into() }).collect();
    }
    let logged_in = logged_in(spec.id);
    let (status, hint) = classify(spec, cli.is_some(), logged_in, gui.as_ref());
    AgentInfo {
        id: spec.id,
        label: spec.label,
        status,
        cli_path: cli.map(|p| p.to_string_lossy().into_owned()),
        version,
        logged_in,
        supports_video: spec.supports_video,
        verified: spec.verified,
        models,
        features,
        gui,
        hint,
    }
}

/// Readiness from what was found. Pure, so a changed MCP registration can be re-applied cheaply.
pub fn classify(spec: &AgentSpec, has_cli: bool, logged_in: bool, gui: Option<&TargetStatus>) -> (AgentStatus, Option<String>) {
    let status = match (has_cli, logged_in) {
        (true, true) => AgentStatus::Ready,
        (true, false) => AgentStatus::NeedsLogin,
        (false, _) if gui.is_some_and(|g| g.registered) => AgentStatus::ReadyGui,
        (false, _) if gui.is_some_and(|g| g.detected) => AgentStatus::GuiOnly,
        (false, _) => AgentStatus::NotInstalled,
    };
    let hint = match status {
        AgentStatus::Ready | AgentStatus::ReadyGui => None,
        AgentStatus::NeedsLogin => Some(spec.login_hint.to_string()),
        AgentStatus::GuiOnly => Some(format!(
            "Aplikasi {} terdeteksi. Klik Hubungkan via MCP, lalu mulai analisis dari aplikasi itu.",
            gui.map(|g| g.label).unwrap_or(spec.label)
        )),
        AgentStatus::NotInstalled => Some(spec.install_hint.to_string()),
    };
    (status, hint)
}

fn target_statuses(server: Option<&ServerCommand>, clients: &[McpClient]) -> Vec<TargetStatus> {
    McpTarget::ALL
        .into_iter()
        .map(|target| {
            let mut status = register::status(target, server);
            if let Some(client) = clients.iter().find(|c| c.target == Some(target)) {
                status.last_seen = Some(client.last_seen);
                status.client = Some(client.display_name());
            }
            status
        })
        .collect()
}

/// Re-read MCP registrations and connected apps (fast, no subprocesses).
pub fn refresh_mcp(report: &mut ScanReport, db: &Db) {
    report.mcp_clients = clients::list(db);
    report.mcp_targets = target_statuses(report.mcp_server.as_ref(), &report.mcp_clients);
    for agent in &mut report.agents {
        let spec = agent.id.spec();
        agent.gui = spec.gui.and_then(|target| report.mcp_targets.iter().find(|t| t.target == target).cloned());
        let (status, hint) = classify(spec, agent.cli_path.is_some(), agent.logged_in, agent.gui.as_ref());
        agent.status = status;
        agent.hint = hint;
    }
}

pub async fn scan(data_dir: &Path) -> ScanReport {
    let server = ServerCommand::current(data_dir).ok();
    let probes = AgentId::ALL.map(|id| probe(id.spec(), server.as_ref()));
    let agents = futures_util::future::join_all(probes).await;
    ScanReport {
        agents,
        mcp_targets: target_statuses(server.as_ref(), &[]),
        mcp_server: server,
        mcp_clients: Vec::new(),
        scanned_at: crate::models::now_secs(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_and_features() {
        assert_eq!(parse_version("2.1.340 (Claude Code)").as_deref(), Some("2.1.340"));
        assert_eq!(parse_version("agy version v1.5.27").as_deref(), Some("1.5.27"));
        assert_eq!(parse_version("codex-cli 0.98.0-alpha.3").as_deref(), Some("0.98.0-alpha.3"));
        assert!(parse_version("no digits").is_none());

        let help = "  --json-schema <schema>  ...\n  --restricted   Restricted mode\n  --tools <tools...>\n  choices: \"dontAsk\", \"plan\"";
        let f = parse_features(help, &["--json-schema", "--restricted", "--tools", "--sandbox", "dontAsk", "--tool"]);
        assert_eq!(f, vec!["--json-schema", "--restricted", "--tools", "dontAsk"]);
    }

    #[test]
    fn agy_models_output() {
        let out = "Fetching available models...\ngemini-4-hydrogen-high\tGemini 4 Hydrogen (High)\nbad line\n\tno id\n";
        let models = parse_agy_models(out);
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].id, "gemini-4-hydrogen-high");
        assert_eq!(models[0].label, "Gemini 4 Hydrogen (High)");
    }

    #[test]
    fn numeric_version_sort() {
        let mut v = vec!["2.1.99", "2.1.340", "2.0.500"];
        v.sort_by_key(|n| version_key(n));
        assert_eq!(v, vec!["2.0.500", "2.1.99", "2.1.340"]);
    }
}
