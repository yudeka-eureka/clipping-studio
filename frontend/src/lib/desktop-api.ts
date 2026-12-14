/**
 * Typed wrappers for desktop-only core commands: installed AI agents, MCP registration,
 * System Doctor, and app settings. Call only when `isTauri()` is true.
 */
import type { Job } from "./api";
import { desktopInvoke } from "./desktop";

export type AgentId = "agy" | "claude" | "codex" | "gemini";
export type AgentStatus = "ready" | "ready_gui" | "needs_login" | "gui_only" | "not_installed";
export type McpTarget = "claude_desktop" | "codex" | "antigravity";

export interface McpTargetStatus {
  target: McpTarget;
  label: string;
  detected: boolean;
  registered: boolean;
  /** Registered for another copy of the app (a dev build, a moved install). */
  stale: boolean;
  config_path: string | null;
  /** Unix seconds this app last connected, and the name it reported. */
  last_seen: number | null;
  client: string | null;
}

/** An app that connected over MCP, by the `clientInfo` it sent. */
export interface McpClient {
  name: string;
  title: string | null;
  version: string | null;
  last_seen: number;
  target: McpTarget | null;
  /** What to call it: its title, a known app name, or the name it sent. */
  label: string;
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
  /** `display`: the command with the home folder as `~`, for people to read and paste. */
  mcp_server: { command: string; args: string[]; display: string } | null;
  mcp_clients: McpClient[];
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
  /** Empty = the spoken language. */
  subtitle_language: string;
  max_concurrent_jobs: number;
  max_concurrent_renders: number;
  ai_timeout_minutes: number;
  job_retention_hours: number;
  manual_prompt_pack: boolean;
  telemetry_enabled: boolean;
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

export interface BufferAccount {
  id: string;
  label: string;
  /** Last 4 characters of the API key, e.g. "…a1b2". */
  key_hint: string;
}

export interface BufferChannel {
  id: string;
  /** `accountId:channelId`, unique across accounts. */
  key: string;
  name: string;
  displayName?: string | null;
  service: string;
  avatar?: string | null;
  isDisconnected: boolean;
  isLocked: boolean;
  supportsVideo: boolean;
  organization: string;
  account_id: string;
  account: string;
}

export interface BufferChannels {
  channels: BufferChannel[];
  /** Accounts that failed (revoked key, quota) while others worked. */
  errors: string[];
  accounts: BufferAccount[];
}

export type MediaHostProvider = "cloudinary" | "r2";

/** Non-secret view of the video host settings (secrets only report whether they are set). */
export interface MediaHostView {
  provider: MediaHostProvider | "";
  cloudinary: {
    cloud_name: string;
    api_key: string;
    has_api_secret: boolean;
    configured: boolean;
  };
  r2: {
    account_id: string;
    access_key_id: string;
    has_secret_access_key: boolean;
    bucket: string;
    public_url: string;
    configured: boolean;
  };
}

/** One readable line of the whole-video transcript (times in seconds from the video start). */
export interface TranscriptLine {
  start: number;
  end: number;
  text: string;
}

/** The transcript whisper made for the AI; see `get_transcript` in the Rust core. */
export interface Transcript {
  /** Spoken language code (detected, or the one the project asked for). */
  language: string | null;
  /** English name of `language`, for codes the webview cannot name. */
  language_name: string | null;
  model: string;
  words: number;
  lines: TranscriptLine[];
}

export type PublishMode = "addToQueue" | "shareNow" | "shareNext" | "customScheduled";

export interface PublishInput {
  channel_ids: string[];
  text: string;
  mode: PublishMode;
  /** ISO 8601 with a timezone; only for `customScheduled`. */
  due_at?: string | null;
}

export const desktopApi = {
  listAgents: (refresh = false) => desktopInvoke<AgentScan>("list_agents", { refresh }),
  connectMcp: (target: McpTarget) => desktopInvoke<AgentScan>("connect_mcp", { target }),
  disconnectMcp: (target: McpTarget) => desktopInvoke<AgentScan>("disconnect_mcp", { target }),
  /** `lang`: the UI language the report's text comes back in. */
  doctor: (lang: string) => desktopInvoke<DoctorReport>("doctor", { lang }),
  getSettings: () => desktopInvoke<DesktopSettings>("get_settings"),
  updateSettings: (patch: Partial<DesktopSettings>) =>
    desktopInvoke<DesktopSettings>("update_settings", { patch }),

  bufferAccounts: () => desktopInvoke<{ accounts: BufferAccount[] }>("buffer_accounts"),
  addBufferAccount: (label: string, apiKey: string) =>
    desktopInvoke<{ added: { id: string; label: string }; accounts: BufferAccount[] }>(
      "add_buffer_account",
      { label, apiKey },
    ),
  renameBufferAccount: (accountId: string, label: string) =>
    desktopInvoke<{ accounts: BufferAccount[] }>("rename_buffer_account", { accountId, label }),
  removeBufferAccount: (accountId: string) =>
    desktopInvoke<{ accounts: BufferAccount[] }>("remove_buffer_account", { accountId }),
  bufferChannels: (refresh = false, accountId: string | null = null) =>
    desktopInvoke<BufferChannels>("buffer_channels", { refresh, accountId }),
  getMediaHost: () => desktopInvoke<MediaHostView>("get_media_host"),
  saveMediaHost: (provider: MediaHostProvider, credentials: Record<string, string>) =>
    desktopInvoke<MediaHostView>("save_media_host", { provider, credentials }),
  removeMediaHost: (provider: MediaHostProvider) =>
    desktopInvoke<MediaHostView>("remove_media_host", { provider }),
  testMediaHost: (provider: MediaHostProvider) =>
    desktopInvoke<{ ok: boolean; message: string }>("test_media_host", { provider }),
  publishClip: (jobId: string, clipId: string, body: PublishInput) =>
    desktopInvoke<Job>("publish_clip", { jobId, clipId, body }),
  refreshPublish: (jobId: string, clipId: string) =>
    desktopInvoke<Job>("refresh_publish", { jobId, clipId }),
  /** `null` until whisper has finished, or when the project has no transcript. */
  getTranscript: (jobId: string) => desktopInvoke<Transcript | null>("get_transcript", { jobId }),
};
