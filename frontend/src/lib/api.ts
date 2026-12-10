/**
 * Client API & Types untuk Clipping Studio Backend (FastAPI).
 *
 * Dua transport: web memakai `fetchApi()` + WebSocket; desktop (Tauri) memanggil perintah Rust
 * lewat `desktopInvoke()` dan memutar media langsung dari disk.
 */
import { ApiError } from "./api-error";
import {
  desktopInvoke,
  desktopJobFileUrl,
  ensureDesktopPaths,
  pickSavePath,
  setDesktopPaths,
  type DesktopPaths,
} from "./desktop";
import { isTauri } from "./runtime";

export { ApiError } from "./api-error";

export interface User {
  id: number;
  username: string;
  email: string;
  display_name?: string | null;
  avatar_url?: string | null;
  credential_token?: string;
  created_at?: string;
}

export interface ClipCaption {
  start: number;
  end: number;
  text: string;
}

export interface Clip {
  id: string;
  title: string;
  start: number;
  end: number;
  hook: string;
  reason: string;
  score: number | null;
  hashtags: string[];
  captions?: ClipCaption[];
  ai_captions?: ClipCaption[];
  status: "pending" | "queued" | "rendering" | "ready" | "error";
  progress: number;
  error: string | null;
  file: string | null;
  srt: string | null;
  vtt: string | null;
  stage?: string;
  version?: number;
  /** Latest posting attempt (Buffer). */
  publish?: ClipPublish | null;
}

export interface ClipPublishResult {
  channel_id: string;
  channel: string;
  service: string;
  account_id?: string | null;
  account?: string | null;
  ok: boolean;
  post_id?: string;
  status?: string | null;
  due_at?: string | null;
  sent_at?: string | null;
  link?: string | null;
  error?: string | null;
}

export interface ClipPublish {
  status: "uploading" | "posting" | "done" | "error";
  progress: number;
  error: string | null;
  results: ClipPublishResult[];
  mode?: string;
  due_at?: string | null;
  started_at?: number;
}

export interface JobLog {
  t: number;
  line: string;
}

export interface Job {
  id: string;
  name: string;
  source_type: "upload" | "url";
  created_at: number;
  status:
    | "queued"
    | "preparing"
    | "downloading"
    | "transcribing"
    | "analyzing"
    | "awaiting_mcp"
    | "cutting"
    | "rendering"
    | "done"
    | "error";
  stage: string;
  updated_at?: number;
  source_url?: string | null;
  /** Cover image inside the job folder (`thumbnail.png`), once extracted. */
  thumbnail?: string | null;
  is_pinned?: boolean;
  ai_agent_id?: string | null;
  ai_model?: string | null;
  progress: number;
  error: string | null;
  source?: string | null;
  meta?: {
    duration?: number;
    width?: number;
    height?: number;
    fps?: number;
    [key: string]: unknown;
  } | null;
  summary?: string | null;
  clips: Clip[];
  logs: JobLog[];
  options: {
    num_clips?: number;
    min_len?: number;
    max_len?: number;
    aspect?: string;
    layout?: string;
    subtitles?: boolean;
    remove_silence?: boolean;
    show_title?: boolean;
    instructions?: string;
    retention_hours?: number;
    [key: string]: unknown;
  };
  retention_hours?: number;
}

export interface SystemHealth {
  status: string;
  disk: {
    total_gb: number;
    used_gb: number;
    free_gb: number;
    percent: number;
  };
  ffmpeg_installed: boolean;
  active_jobs: number;
  active_tasks: number;
  timestamp: string;
}

export interface StudioConfig {
  /** `tauri` on desktop; absent on the web backend. */
  runtime?: "tauri";
  app_version?: string;
  paths?: DesktopPaths;
  provider: string;
  public_mode: boolean;
  providers: Record<
    string,
    {
      label: string;
      video: boolean;
      has_key: boolean;
      key_hint: string;
      model: string;
      default_model: string;
    }
  >;
  has_key: boolean;
  key_hint: string;
  model: string;
  ffmpeg: boolean;
  subtitles_supported: boolean;
  face_tracking: boolean;
  whisper_model: string;
  whisper_models: string[];
  whisper_downloaded?: Record<string, boolean>;
  whisper_language: string;
  whisper_languages: string[];
  /** Desktop: human-readable labels for the lists above. */
  whisper_model_labels?: Record<string, string>;
  whisper_language_labels?: Record<string, string>;
  /** Desktop: default subtitle language ("" = the spoken language). */
  subtitle_language?: string;
  /** Desktop: languages subtitles can be translated into (labels in whisper_language_labels). */
  subtitle_languages?: string[];
  aspects: string[];
  max_filesize_mb: number;
  max_duration_minutes: number;
  job_retention_hours: number;
  limits: {
    cooldown_seconds?: number;
    jobs_per_window: number;
    window_seconds: number;
    max_concurrent_jobs: number;
    max_concurrent_renders: number;
    execution_timeout_minutes: number;
  };
  media_host?: string;
  server_media_configured?: boolean;
  server_media_provider?: string | null;
  media?: Record<string, string>;
  buffer_accounts?: Array<{ id: string; name: string }>;
}

const TOKEN_KEY = "clipping_auth_token";
const SESSION_KEY = "clipping_session_id";

export function getAnonymousSessionId(): string {
  if (typeof window === "undefined" || !window.localStorage) return "default-session-id";
  try {
    let sid = window.localStorage.getItem(SESSION_KEY);
    if (!sid || sid.length < 10) {
      if (typeof crypto !== "undefined" && typeof crypto.randomUUID === "function") {
        sid = crypto.randomUUID();
      } else {
        sid =
          "sess-" +
          Math.random().toString(36).substring(2, 15) +
          Math.random().toString(36).substring(2, 15);
      }
      window.localStorage.setItem(SESSION_KEY, sid);
    }
    return sid;
  } catch {
    return "fallback-session-id";
  }
}

export function getStoredToken(): string | null {
  if (typeof window === "undefined" || !window.localStorage) return null;
  return window.localStorage.getItem(TOKEN_KEY);
}

export function setStoredToken(token: string | null): void {
  if (typeof window === "undefined" || !window.localStorage) return;
  if (token) {
    window.localStorage.setItem(TOKEN_KEY, token);
  } else {
    window.localStorage.removeItem(TOKEN_KEY);
  }
}

export function getApiBaseUrl(): string {
  if (typeof import.meta !== "undefined" && import.meta.env?.VITE_API_URL) {
    return import.meta.env.VITE_API_URL.replace(/\/$/, "");
  }
  return "";
}

export function getMediaUrl(jobId: string, path: string): string {
  if (!path) return "";
  if (path.startsWith("http://") || path.startsWith("https://")) return path;
  if (isTauri()) return desktopJobFileUrl(jobId, path);
  const base = getApiBaseUrl();
  const cleanPath = path.startsWith("/") ? path.slice(1) : path;
  let url = `${base}/media/${jobId}/${cleanPath}`;
  const token = getStoredToken();
  const sid = getAnonymousSessionId();
  const params = new URLSearchParams();
  if (token) params.set("token", token);
  if (sid) params.set("session_id", sid);
  const q = params.toString();
  if (q) {
    url += (url.includes("?") ? "&" : "?") + q;
  }
  return url;
}

export function getWsUrl(): string {
  const explicitWs =
    typeof import.meta !== "undefined" ? import.meta.env?.["VITE_WS_URL"]?.trim() : "";
  let url = "";
  if (explicitWs) {
    url = explicitWs.replace(/\/$/, "");
    if (!url.endsWith("/ws")) {
      url = `${url}/ws`;
    }
  } else {
    const base = getApiBaseUrl();
    if (base) {
      const wsProto = base.startsWith("https") ? "wss:" : "ws:";
      const host = base.replace(/^https?:\/\//, "");
      url = `${wsProto}//${host}/ws`;
    } else if (typeof window !== "undefined") {
      const proto = window.location.protocol === "https:" ? "wss:" : "ws:";
      url = `${proto}//${window.location.host}/ws`;
    } else {
      url = "ws://127.0.0.1:8765/ws";
    }
  }
  const token = getStoredToken();
  const sid = getAnonymousSessionId();
  const params = new URLSearchParams();
  if (token) params.set("token", token);
  if (sid) params.set("session_id", sid);
  const q = params.toString();
  if (q) {
    url += (url.includes("?") ? "&" : "?") + q;
  }
  return url;
}

export async function fetchApi<T = unknown>(
  endpoint: string,
  options: RequestInit = {},
): Promise<T> {
  const base = getApiBaseUrl();
  const cleanEndpoint = endpoint.startsWith("/") ? endpoint : `/${endpoint}`;
  const url = `${base}${cleanEndpoint}`;

  const headers = new Headers(options.headers || {});

  // Send Bearer token if present
  const token = getStoredToken();
  if (token && !headers.has("Authorization")) {
    headers.set("Authorization", `Bearer ${token}`);
  }

  // Send consistent anonymous session ID for cross-origin tracking
  const sid = getAnonymousSessionId();
  if (sid && !headers.has("X-Session-ID")) {
    headers.set("X-Session-ID", sid);
  }

  // Set default JSON Content-Type if body is string/object and not FormData
  if (options.body && !(options.body instanceof FormData) && !headers.has("Content-Type")) {
    headers.set("Content-Type", "application/json");
  }

  const response = await fetch(url, {
    ...options,
    headers,
    credentials: "include", // Send and receive cookies across origins / proxies
  });

  if (!response.ok) {
    let errorDetail = "";
    try {
      const data = (await response.json()) as Record<string, unknown>;
      errorDetail = String(data.detail || data.message || data.error || JSON.stringify(data));
    } catch {
      errorDetail = await response.text();
    }
    const retryHeader = response.headers.get("retry-after");
    const retryAfter =
      retryHeader && /^\d+$/.test(retryHeader.trim()) ? Number(retryHeader.trim()) : undefined;
    throw new ApiError(
      response.status,
      errorDetail || `Request failed with status ${response.status}`,
      errorDetail,
      retryAfter,
    );
  }

  // Handle empty or file responses
  const contentType = response.headers.get("content-type") || "";
  if (contentType.includes("application/json")) {
    return (await response.json()) as T;
  }
  return (await response.text()) as unknown as T;
}

// ----------------- Auth Endpoints -----------------

/** Desktop: the JWT stays in the OS keychain on the Rust side; the webview only sees the user. */
type DesktopAuthResult = { ok: boolean; user: User; token: string; credential_token?: string };

export const apiAuth = {
  async register(username: string, email: string, password: string) {
    if (isTauri()) {
      const res = await desktopInvoke<{ ok: boolean; user: User }>("auth_register", {
        username,
        email,
        password,
      });
      return { ...res, token: "" } as DesktopAuthResult;
    }
    const data = await fetchApi<{
      ok: boolean;
      user: User;
      token: string;
      credential_token?: string;
    }>("/api/auth/register", {
      method: "POST",
      body: JSON.stringify({ username, email, password }),
    });
    if (data.token) setStoredToken(data.token);
    return data;
  },

  async login(username_or_email: string, password: string) {
    if (isTauri()) {
      const res = await desktopInvoke<{ ok: boolean; user: User }>("auth_login", {
        usernameOrEmail: username_or_email,
        password,
      });
      return { ...res, token: "" } as DesktopAuthResult;
    }
    const data = await fetchApi<{
      ok: boolean;
      user: User;
      token: string;
      credential_token?: string;
    }>("/api/auth/login", {
      method: "POST",
      body: JSON.stringify({ username_or_email, password }),
    });
    if (data.token) setStoredToken(data.token);
    return data;
  },

  async me() {
    if (isTauri()) {
      return await desktopInvoke<{ ok: boolean; user: User | null; offline?: boolean }>("auth_me");
    }
    return await fetchApi<{ ok: boolean; user: User | null }>("/api/auth/me");
  },

  async logout() {
    if (isTauri()) {
      await desktopInvoke("auth_logout");
      return;
    }
    try {
      await fetchApi("/api/auth/logout", { method: "POST" });
    } finally {
      setStoredToken(null);
    }
  },

  async changeName(display_name: string) {
    return await fetchApi<{ ok: boolean; display_name: string; user?: User }>(
      "/api/profile/change-name",
      {
        method: "POST",
        body: JSON.stringify({ display_name }),
      },
    );
  },

  async changePassword(old_password: string, new_password: string) {
    return await fetchApi<{ ok: boolean }>("/api/profile/change-pw", {
      method: "POST",
      body: JSON.stringify({ old_password, new_password }),
    });
  },

  async changePhoto(avatarFile: File) {
    const formData = new FormData();
    formData.append("avatar", avatarFile);
    return await fetchApi<{ ok: boolean; avatar_url: string; user?: User }>(
      "/api/profile/change-photo",
      {
        method: "POST",
        body: formData,
      },
    );
  },

  async regenerateToken() {
    return await fetchApi<{ ok: boolean; credential_token: string }>("/api/auth/token/regenerate", {
      method: "POST",
    });
  },

  async updateCustomToken(token: string) {
    return await fetchApi<{ ok: boolean; credential_token: string }>("/api/auth/token", {
      method: "PATCH",
      body: JSON.stringify({ token }),
    });
  },
};

// ----------------- Jobs Endpoints -----------------

/** A new project: a browser `File` (web upload), a local path (desktop), or a link. */
export interface CreateJobInput {
  file?: File | null;
  path?: string | null;
  url?: string | null;
  options: Record<string, unknown>;
  /** Web only: selected AI provider/model headers. */
  headers?: Record<string, string>;
}

export function desktopUnavailable(feature: string): ApiError {
  return new ApiError(501, `${feature} belum tersedia di aplikasi desktop.`);
}

export const apiJobs = {
  async list(): Promise<Job[]> {
    if (isTauri()) {
      await ensureDesktopPaths();
      return await desktopInvoke<Job[]>("list_jobs");
    }
    return await fetchApi<Job[]>("/api/jobs");
  },

  async create(input: CreateJobInput): Promise<Job> {
    if (isTauri()) {
      return await desktopInvoke<Job>("create_job", {
        input: { source_path: input.path ?? null, url: input.url ?? null, options: input.options },
      });
    }
    const formData = new FormData();
    if (input.file) {
      formData.append("file", input.file);
    } else {
      formData.append("url", (input.url ?? "").trim());
    }
    formData.append("options", JSON.stringify(input.options));
    return await fetchApi<Job>("/api/jobs", {
      method: "POST",
      body: formData,
      headers: input.headers || {},
    });
  },

  async delete(jobId: string): Promise<{ ok: boolean }> {
    if (isTauri()) return await desktopInvoke<{ ok: boolean }>("delete_job", { jobId });
    return await fetchApi<{ ok: boolean }>(`/api/jobs/${jobId}`, {
      method: "DELETE",
    });
  },

  /** Desktop only: stop a running project. */
  async cancel(jobId: string): Promise<Job> {
    if (!isTauri()) throw new ApiError(501, "Pembatalan hanya tersedia di aplikasi desktop.");
    return await desktopInvoke<Job>("cancel_job", { jobId });
  },

  /** Desktop stores pins in SQLite; the web keeps them in this browser (see `lib/projects`). */
  async setPinned(jobId: string, pinned: boolean): Promise<Job | null> {
    if (isTauri()) return await desktopInvoke<Job>("set_job_pinned", { jobId, pinned });
    return null;
  },

  async retry(jobId: string, headers?: Record<string, string>): Promise<Job> {
    if (isTauri()) return await desktopInvoke<Job>("retry_job", { jobId });
    return await fetchApi<Job>(`/api/jobs/${jobId}/retry`, {
      method: "POST",
      headers: headers || {},
    });
  },

  async rerender(
    jobId: string,
    options: {
      aspect?: string;
      layout?: string;
      subtitles?: boolean;
      remove_silence?: boolean;
      show_title?: boolean;
      logo_id?: string | null;
      intro_id?: string | null;
      outro_id?: string | null;
      target_clip_ids?: string[];
      clip_ranges?: Record<string, { start: number; end: number }>;
    },
  ): Promise<Job> {
    const body = {
      aspect: options.aspect || "9:16",
      layout: options.layout || "face",
      subtitles: options.subtitles ?? true,
      remove_silence: options.remove_silence ?? true,
      show_title: options.show_title ?? true,
      logo_id: options.logo_id,
      intro_id: options.intro_id,
      outro_id: options.outro_id,
      target_clip_ids: options.target_clip_ids,
      clip_ranges: options.clip_ranges,
    };
    if (isTauri()) return await desktopInvoke<Job>("rerender_job", { jobId, body });
    return await fetchApi<Job>(`/api/jobs/${jobId}/rerender`, {
      method: "POST",
      body: JSON.stringify(body),
    });
  },

  async addClip(
    jobId: string,
    clip: { start: number; end: number; title: string; hook?: string },
  ): Promise<Clip> {
    if (isTauri()) return await desktopInvoke<Clip>("add_clip", { jobId, body: clip });
    return await fetchApi<Clip>(`/api/jobs/${jobId}/clips`, {
      method: "POST",
      body: JSON.stringify(clip),
    });
  },

  async updateClip(
    jobId: string,
    clipId: string,
    data: { start?: number; end?: number; title?: string; hook?: string },
  ): Promise<Clip> {
    if (isTauri()) return await desktopInvoke<Clip>("update_clip", { jobId, clipId, body: data });
    return await fetchApi<Clip>(`/api/jobs/${jobId}/clips/${clipId}`, {
      method: "PATCH",
      body: JSON.stringify(data),
    });
  },

  async deleteClip(jobId: string, clipId: string): Promise<{ ok: boolean }> {
    if (isTauri()) return await desktopInvoke<{ ok: boolean }>("delete_clip", { jobId, clipId });
    return await fetchApi<{ ok: boolean }>(`/api/jobs/${jobId}/clips/${clipId}`, {
      method: "DELETE",
    });
  },

  getDownloadAllUrl(jobId: string): string {
    const base = getApiBaseUrl();
    let url = `${base}/api/jobs/${jobId}/download-all`;
    const token = getStoredToken();
    const sid = getAnonymousSessionId();
    const params = new URLSearchParams();
    if (token) params.set("token", token);
    if (sid) params.set("session_id", sid);
    const q = params.toString();
    if (q) {
      url += (url.includes("?") ? "&" : "?") + q;
    }
    return url;
  },

  /**
   * Save every ready clip as one ZIP. Web: browser download. Desktop: native save dialog, then
   * the core writes the archive. Returns false when the user cancelled the dialog.
   */
  async exportAll(jobId: string, jobName?: string): Promise<boolean> {
    if (isTauri()) {
      const safe = (jobName || jobId)
        .replace(/[^A-Za-z0-9._-]+/g, "_")
        .replace(/^[._]+|[._]+$/g, "");
      const dest = await pickSavePath(`clips_${(safe || jobId).slice(0, 80)}.zip`, "zip");
      if (!dest) return false;
      await desktopInvoke<string>("export_clips", { jobId, dest });
      return true;
    }
    if (typeof window !== "undefined") window.open(apiJobs.getDownloadAllUrl(jobId), "_blank");
    return true;
  },

  /** Desktop only: open the project folder (or reveal one file in it). */
  async openFolder(jobId: string, relative?: string): Promise<void> {
    if (!isTauri()) return;
    await desktopInvoke("open_job_folder", { jobId, relative: relative ?? null });
  },

  async publishClip(
    jobId: string,
    clipId: string,
    channels: string[],
    text?: string,
  ): Promise<unknown> {
    if (isTauri()) throw desktopUnavailable("Posting ke Buffer");
    return await fetchApi(`/api/jobs/${jobId}/clips/${clipId}/publish`, {
      method: "POST",
      body: JSON.stringify({ channels, text }),
    });
  },
};

// ----------------- Config & Settings Endpoints -----------------

export const apiConfig = {
  async get(): Promise<StudioConfig> {
    if (isTauri()) {
      const cfg = await desktopInvoke<StudioConfig>("get_studio_config");
      setDesktopPaths(cfg.paths);
      return cfg;
    }
    return await fetchApi<StudioConfig>("/api/config");
  },

  async save(
    cfg: Partial<StudioConfig> & {
      api_key?: string;
      model?: string;
      buffer_api_key?: string;
    },
  ): Promise<StudioConfig> {
    return await fetchApi<StudioConfig>("/api/config", {
      method: "POST",
      body: JSON.stringify(cfg),
    });
  },

  async getModels(
    provider?: string,
    apiKey?: string,
    model?: string,
  ): Promise<{ provider: string; models: string[] }> {
    const headers: Record<string, string> = {};
    if (provider) headers["X-AI-Provider"] = provider;
    if (apiKey) headers["X-AI-Key"] = apiKey;
    if (model) headers["X-AI-Model"] = model;
    const query = provider ? `?provider=${encodeURIComponent(provider)}` : "";
    return await fetchApi<{ provider: string; models: string[] }>(`/api/models${query}`, {
      headers,
    });
  },

  async getAiCredentials(): Promise<Record<string, unknown>> {
    return await fetchApi<Record<string, unknown>>("/api/credentials/ai");
  },

  async saveAiCredentials(data: {
    provider: string;
    key?: string;
    model?: string;
  }): Promise<Record<string, unknown>> {
    return await fetchApi<Record<string, unknown>>("/api/credentials/ai", {
      method: "POST",
      body: JSON.stringify(data),
    });
  },

  async deleteAiCredentials(provider?: string): Promise<{ ok: boolean }> {
    const query = provider ? `?provider=${encodeURIComponent(provider)}` : "";
    return await fetchApi<{ ok: boolean }>(`/api/credentials/ai${query}`, {
      method: "DELETE",
    });
  },

  async getMediaCredentials(): Promise<Record<string, unknown>> {
    return await fetchApi<Record<string, unknown>>("/api/credentials/media");
  },

  async saveMediaCredentials(data: {
    host: string;
    [key: string]: unknown;
  }): Promise<Record<string, unknown>> {
    return await fetchApi<Record<string, unknown>>("/api/credentials/media", {
      method: "POST",
      body: JSON.stringify(data),
    });
  },

  async deleteMediaCredentials(): Promise<{ ok: boolean }> {
    return await fetchApi<{ ok: boolean }>("/api/credentials/media", {
      method: "DELETE",
    });
  },

  async getHealth(): Promise<SystemHealth> {
    return await fetchApi<SystemHealth>("/api/system/health");
  },

  async getBufferAccounts(): Promise<unknown[]> {
    return await fetchApi<unknown[]>("/api/buffer/accounts");
  },

  async getBufferChannels(): Promise<unknown[]> {
    return await fetchApi<unknown[]>("/api/buffer/channels");
  },
};
