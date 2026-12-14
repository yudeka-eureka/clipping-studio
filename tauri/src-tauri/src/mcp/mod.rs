//! Local MCP server (`clipping-studio --mcp`) for GUI agent apps (Claude Desktop, Antigravity,
//! Codex Desktop), the config merger that registers it in those apps, and the record of which
//! apps connected.

pub mod clients;
pub mod register;
pub mod server;
