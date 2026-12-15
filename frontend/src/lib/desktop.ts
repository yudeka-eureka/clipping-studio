/**
 * Tauri transport: `invoke` commands, local media URLs and native dialogs.
 * Only call these when `isTauri()` is true.
 */
import { convertFileSrc, invoke } from "@tauri-apps/api/core";

import { ApiError } from "./api-error";

export interface DesktopPaths {
  data_dir: string;
  jobs_dir: string;
  branding_dir: string;
  sep: string;
}

/** Rust `AppError` as serialized by the core: `{ kind, status, message }`. */
interface CoreError {
  kind?: string;
  status?: number;
  message?: string;
}

let desktopPaths: DesktopPaths | null = null;

export function setDesktopPaths(paths: DesktopPaths | null | undefined): void {
  desktopPaths = paths ?? null;
}

export function getDesktopPaths(): DesktopPaths | null {
  return desktopPaths;
}

/** `invoke` that turns core errors into the same `ApiError` the web transport throws. */
export async function desktopInvoke<T>(
  command: string,
  args?: Record<string, unknown>,
): Promise<T> {
  try {
    return await invoke<T>(command, args);
  } catch (err) {
    if (err && typeof err === "object" && "message" in err) {
      const e = err as CoreError;
      throw new ApiError(e.status ?? 500, e.message || "Terjadi kesalahan.", e);
    }
    throw new ApiError(500, typeof err === "string" ? err : "Terjadi kesalahan.", err);
  }
}

/** Load (once) the data folders the core reports, needed to build local media URLs. */
export async function ensureDesktopPaths(): Promise<DesktopPaths | null> {
  if (desktopPaths) return desktopPaths;
  const cfg = await desktopInvoke<{ paths?: DesktopPaths }>("get_studio_config");
  setDesktopPaths(cfg.paths);
  return desktopPaths;
}

/** Asset-protocol URL for a file inside a job folder (`clips/abc.mp4`, `thumbnail.png`). */
export function desktopJobFileUrl(jobId: string, relativePath: string): string {
  if (!desktopPaths || !relativePath) return "";
  const sep = desktopPaths.sep || "/";
  const parts = [jobId, ...relativePath.split(/[\\/]+/)].filter(
    (p) => p && p !== ".." && p !== ".",
  );
  return convertFileSrc(`${desktopPaths.jobs_dir}${sep}${parts.join(sep)}`);
}

export const VIDEO_EXTENSIONS = ["mp4", "mov", "m4v", "webm", "mkv"] as const;

export function fileNameFromPath(path: string): string {
  return path.split(/[\\/]/).pop() || path;
}

export function isVideoPath(path: string): boolean {
  const ext = path.split(".").pop()?.toLowerCase() ?? "";
  return (VIDEO_EXTENSIONS as readonly string[]).includes(ext);
}

/** Native file picker: returns a path, so multi-GB videos are never read into the webview. */
export async function pickVideoPath(title?: string): Promise<string | null> {
  const { open } = await import("@tauri-apps/plugin-dialog");
  const picked = await open({
    ...(title ? { title } : {}),
    multiple: false,
    directory: false,
    filters: [{ name: "Video", extensions: [...VIDEO_EXTENSIONS] }],
  });
  return typeof picked === "string" ? picked : null;
}

export async function pickSavePath(defaultPath: string, extension: string): Promise<string | null> {
  const { save } = await import("@tauri-apps/plugin-dialog");
  const picked = await save({
    defaultPath,
    filters: [{ name: extension.toUpperCase(), extensions: [extension] }],
  });
  return picked ?? null;
}

/**
 * Window-level file drops. Tauri intercepts OS drag-and-drop (HTML5 `drop` gets no files), so
 * screens that accept videos subscribe here. Returns an unsubscribe function.
 */
export async function onDesktopFileDrop(handlers: {
  onHover?: (hovering: boolean) => void;
  onDrop: (paths: string[]) => void;
}): Promise<() => void> {
  const { getCurrentWebview } = await import("@tauri-apps/api/webview");
  return getCurrentWebview().onDragDropEvent((event) => {
    const payload = event.payload;
    if (payload.type === "enter" || payload.type === "over") {
      handlers.onHover?.(true);
    } else if (payload.type === "drop") {
      handlers.onHover?.(false);
      handlers.onDrop(payload.paths);
    } else {
      handlers.onHover?.(false);
    }
  });
}

/** Subscribe to a core event (`job:updated`, `job:progress`, ...). Returns an unsubscribe function. */
export async function listenDesktop<T>(
  event: string,
  handler: (payload: T) => void,
): Promise<() => void> {
  const { listen } = await import("@tauri-apps/api/event");
  return listen<T>(event, (e) => handler(e.payload));
}
