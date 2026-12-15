//! Installed AI agents (`agy`, `claude`, `codex`, `gemini`): discovery, readiness, and
//! non-interactive clip analysis through each tool's own CLI and login.
//!
//! Security boundary: Clipping Studio never reads another tool's credential files (only checks
//! that they exist), runs every agent inside `jobs/<id>/ai_input/` with read-only tools, and keeps
//! prompts and transcripts in files or stdin instead of the command line.

pub mod analysis;
pub mod runner;
pub mod scanner;
pub mod staging;

mod agy;
mod claude;
mod codex;
mod gemini;

use serde::{Deserialize, Serialize};

use crate::mcp::register::{McpTarget, TargetStatus};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentId {
    Agy,
    Claude,
    Codex,
    Gemini,
}

impl AgentId {
    pub const ALL: [AgentId; 4] = [AgentId::Agy, AgentId::Claude, AgentId::Codex, AgentId::Gemini];

    pub fn as_str(self) -> &'static str {
        match self {
            AgentId::Agy => "agy",
            AgentId::Claude => "claude",
            AgentId::Codex => "codex",
            AgentId::Gemini => "gemini",
        }
    }

    pub fn parse(raw: &str) -> Option<AgentId> {
        AgentId::ALL.into_iter().find(|a| a.as_str() == raw)
    }

    pub fn spec(self) -> &'static AgentSpec {
        match self {
            AgentId::Agy => &agy::SPEC,
            AgentId::Claude => &claude::SPEC,
            AgentId::Codex => &codex::SPEC,
            AgentId::Gemini => &gemini::SPEC,
        }
    }
}

/// Static facts about one agent CLI.
pub struct AgentSpec {
    pub id: AgentId,
    pub label: &'static str,
    /// Binary names to look for (without `.exe`/`.cmd`, `which` adds those on Windows).
    pub binaries: &'static [&'static str],
    /// Arguments that print the help text we read supported flags from.
    pub help_args: &'static [&'static str],
    /// Flags whose presence changes how we call the CLI.
    pub feature_flags: &'static [&'static str],
    /// Can look at `proxy.mp4` itself (others get transcript + keyframes).
    pub supports_video: bool,
    /// Checked end-to-end against a real install while building this app.
    pub verified: bool,
    /// Curated `--model` choices; the user can also type any id.
    pub model_presets: &'static [(&'static str, &'static str)],
    /// GUI app that can use our MCP server instead of the CLI.
    pub gui: Option<McpTarget>,
    pub install_hint: &'static str,
    pub login_hint: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentStatus {
    /// CLI installed and a login marker was found.
    Ready,
    /// No CLI, but the GUI app is connected to our MCP server.
    ReadyGui,
    /// CLI installed, but no login marker (it may still work, e.g. a keychain login).
    NeedsLogin,
    /// GUI app found, MCP not connected yet.
    GuiOnly,
    NotInstalled,
}

#[derive(Debug, Clone, Serialize)]
pub struct ModelOption {
    pub id: String,
    pub label: String,
}

/// One scanned agent, as shown in Settings and the Studio form.
#[derive(Debug, Clone, Serialize)]
pub struct AgentInfo {
    pub id: AgentId,
    pub label: &'static str,
    pub status: AgentStatus,
    pub cli_path: Option<String>,
    pub version: Option<String>,
    pub logged_in: bool,
    pub supports_video: bool,
    pub verified: bool,
    pub models: Vec<ModelOption>,
    /// Supported optional flags found in `--help` (drives version-specific arguments).
    pub features: Vec<String>,
    pub gui: Option<TargetStatus>,
    pub hint: Option<String>,
}

impl AgentInfo {
    pub fn has(&self, flag: &str) -> bool {
        self.features.iter().any(|f| f == flag)
    }

    /// The CLI can run a job headlessly.
    pub fn runnable(&self) -> bool {
        self.cli_path.is_some()
    }
}
