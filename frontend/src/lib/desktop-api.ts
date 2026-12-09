/**
 * Typed wrappers for desktop-only core commands: installed AI agents, MCP registration,
 * System Doctor, and app settings. Call only when `isTauri()` is true.
 */
import { desktopInvoke } from "./desktop";

export type AgentId = "agy" | "claude" | "codex" | "gemini";
export type AgentStatus = "ready" | "ready_gui" | "needs_login" | "gui_only" | "not_installed";
export type McpTarget = "claude_desktop" | "codex" | "antigravity";

export interface McpTargetStatus {
  target: McpTarget;
  label: string;
  detected: boolean;
  registered: boolean;
  config_path: string | null;
}

export interface AgentInfo {
  id: AgentId;
  label: string;
  status: AgentStatus;
  cli_path: string | null;
  version: string | null;
  logged_in: boolean;
  supports_video: boolean;
  verified: boolean;
  models: { id: string; label: string }[];
  features: string[];
  gui: McpTargetStatus | null;
  hint: string | null;
}

export interface AgentScan {
  agents: AgentInfo[];
  mcp_targets: McpTargetStatus[];
  mcp_server: { command: string; args: string[] } | null;
  scanned_at: number;
}

export type CheckStatus = "ok" | "warning" | "missing" | "error";

export interface DoctorCheck {
  id: string;
  label: string;
  status: CheckStatus;
  detail: string;
  required: boolean;
  path: string | null;
  version: string | null;
  source: "env" | "bundled" | "downloaded" | "system" | null;
  hint: string | null;
}

export interface DoctorReport {
  checks: DoctorCheck[];
  capabilities: { face_tracking: boolean; subtitles_supported: boolean; ffmpeg: boolean };
  disk: { total_gb: number; free_gb: number; status: string } | null;
  secret_backend: "os_keychain" | "encrypted_file";
  os: string;
  arch: string;
  data_dir: string;
  app_version: string;
}

/** `AppSettings` in the Rust core (only the fields the UI edits are listed). */
export interface DesktopSettings {
  default_agent: string | null;
  agent_models: Record<string, string>;
  analysis_mode: "video" | "keyframes";
  whisper_model: string;
  whisper_language: string;
  max_concurrent_jobs: number;
  max_concurrent_renders: number;
  ai_timeout_minutes: number;
  job_retention_hours: number;
  manual_prompt_pack: boolean;
  telemetry_enabled: boolean;
  vps_url: string;
  /** yt-dlp reads YouTube cookies from this browser (`null` = off). */
  ytdlp_cookies_from_browser: string | null;
  last_agent_scan: number | null;
}

/** Browsers yt-dlp can read cookies from (mirrors `COOKIE_BROWSERS` in the Rust core). */
export const COOKIE_BROWSERS = [
  "firefox",
  "chrome",
  "chromium",
  "brave",
  "edge",
  "opera",
  "vivaldi",
  "safari",
] as const;

/** Pseudo agent id: a GUI app analyses the job through the MCP server. */
export const MCP_AGENT = "mcp";

/** Agents a new project can use right away. */
export function usableAgents(scan: AgentScan | null): AgentInfo[] {
  return (scan?.agents ?? []).filter((a) => a.status === "ready" || a.status === "needs_login");
}

export const desktopApi = {
  listAgents: (refresh = false) => desktopInvoke<AgentScan>("list_agents", { refresh }),
  connectMcp: (target: McpTarget) => desktopInvoke<AgentScan>("connect_mcp", { target }),
  disconnectMcp: (target: McpTarget) => desktopInvoke<AgentScan>("disconnect_mcp", { target }),
  doctor: () => desktopInvoke<DoctorReport>("doctor"),
  getSettings: () => desktopInvoke<DesktopSettings>("get_settings"),
  updateSettings: (patch: Partial<DesktopSettings>) =>
    desktopInvoke<DesktopSettings>("update_settings", { patch }),
};
