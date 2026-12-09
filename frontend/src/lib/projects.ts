/**
 * Projects gallery rules (time buckets, search, filters, sort) as pure functions, plus the small
 * browser-side stores the gallery needs on the web (pins) and on both runtimes (last preset).
 */
import type { Job } from "./api";

export type TimeBucket = "today" | "yesterday" | "week" | "month" | "older";
export const TIME_BUCKETS: TimeBucket[] = ["today", "yesterday", "week", "month", "older"];

export type ProjectState = "ready" | "processing" | "queued" | "failed";
export type StatusFilter = "all" | "ready" | "processing" | "failed" | "pinned";
export type SourceFilter = "all" | "upload" | "url";
export type SortKey = "updated" | "newest" | "name" | "clips" | "score";
export type ViewMode = "grid" | "list";

export interface ProjectFilters {
  query: string;
  time: "all" | TimeBucket;
  status: StatusFilter;
  source: SourceFilter;
  aspect: string; // "all" or an aspect id
  agent: string; // "all" or an agent id
  sort: SortKey;
}

export const DEFAULT_FILTERS: ProjectFilters = {
  query: "",
  time: "all",
  status: "all",
  source: "all",
  aspect: "all",
  agent: "all",
  sort: "updated",
};

export const AGENT_IDS = ["agy", "claude", "codex", "gemini"] as const;

function startOfDay(d: Date): number {
  return new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
}

/** Calendar buckets in local time. Weeks start on Monday. */
export function timeBucket(tsSeconds: number, now: Date = new Date()): TimeBucket {
  const ts = tsSeconds * 1000;
  const today = startOfDay(now);
  if (ts >= today) return "today";
  const yesterday = new Date(now.getFullYear(), now.getMonth(), now.getDate() - 1).getTime();
  if (ts >= yesterday) return "yesterday";
  const daysSinceMonday = (now.getDay() + 6) % 7;
  const weekStart = new Date(
    now.getFullYear(),
    now.getMonth(),
    now.getDate() - daysSinceMonday,
  ).getTime();
  if (ts >= weekStart) return "week";
  const monthStart = new Date(now.getFullYear(), now.getMonth(), 1).getTime();
  if (ts >= monthStart) return "month";
  return "older";
}

export function lastActivity(job: Job): number {
  return job.updated_at ?? job.created_at ?? 0;
}

export function projectState(job: Job): ProjectState {
  if (job.status === "error") return "failed";
  const busyClip = job.clips?.some((c) => c.status === "queued" || c.status === "rendering");
  if (job.status === "done") return busyClip ? "processing" : "ready";
  if (job.status === "queued") return "queued";
  return "processing";
}

/** Running or waiting: drives the live border progress and the sidebar activity dot. */
export function isActiveProject(job: Job): boolean {
  const state = projectState(job);
  return state === "processing" || state === "queued";
}

export function topScore(job: Job): number | null {
  const scores = (job.clips ?? [])
    .map((c) => c.score)
    .filter((s): s is number => typeof s === "number" && Number.isFinite(s));
  return scores.length ? Math.max(...scores) : null;
}

/** `42:18`, `1:02:03`, or `--:--` while the duration is unknown. */
export function formatDuration(seconds: number | null | undefined): string {
  if (typeof seconds !== "number" || !Number.isFinite(seconds) || seconds <= 0) return "--:--";
  const total = Math.round(seconds);
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  const pad = (n: number) => String(n).padStart(2, "0");
  return h > 0 ? `${h}:${pad(m)}:${pad(s)}` : `${m}:${pad(s)}`;
}

/** Text a user might remember a project by: title, source, AI summary, clip titles/hooks/tags. */
function searchableText(job: Job): string {
  const parts: string[] = [
    job.name ?? "",
    job.source_url ?? "",
    job.source ?? "",
    job.summary ?? "",
  ];
  for (const clip of job.clips ?? []) {
    parts.push(clip.title ?? "", clip.hook ?? "", ...(clip.hashtags ?? []));
  }
  return parts.join(" \n ").toLowerCase();
}

/** Every whitespace-separated term must appear somewhere (order does not matter). */
export function matchesQuery(job: Job, query: string): boolean {
  const terms = query.toLowerCase().split(/\s+/).filter(Boolean);
  if (terms.length === 0) return true;
  const text = searchableText(job);
  return terms.every((t) => text.includes(t));
}

export function isPinned(job: Job, localPins: ReadonlySet<string>): boolean {
  return Boolean(job.is_pinned) || localPins.has(job.id);
}

function agentOf(job: Job): string {
  const fromOptions =
    typeof job.options?.["agent"] === "string" ? (job.options["agent"] as string) : "";
  return job.ai_agent_id || fromOptions;
}

export function filterProjects(
  jobs: Job[],
  filters: ProjectFilters,
  localPins: ReadonlySet<string> = new Set(),
  now: Date = new Date(),
): Job[] {
  return jobs.filter((job) => {
    if (filters.time !== "all" && timeBucket(lastActivity(job), now) !== filters.time) return false;
    if (filters.status === "pinned") {
      if (!isPinned(job, localPins)) return false;
    } else if (filters.status !== "all") {
      const state = projectState(job);
      const wanted = filters.status === "processing" ? ["processing", "queued"] : [filters.status];
      if (!wanted.includes(state)) return false;
    }
    if (filters.source !== "all" && job.source_type !== filters.source) return false;
    if (filters.aspect !== "all" && (job.options?.aspect ?? "9:16") !== filters.aspect)
      return false;
    if (filters.agent !== "all" && agentOf(job) !== filters.agent) return false;
    return matchesQuery(job, filters.query);
  });
}

/** Pinned projects first, then by the chosen key. Stable for ties. */
export function sortProjects(
  jobs: Job[],
  sort: SortKey,
  localPins: ReadonlySet<string> = new Set(),
): Job[] {
  const compare = (a: Job, b: Job): number => {
    switch (sort) {
      case "newest":
        return (b.created_at ?? 0) - (a.created_at ?? 0);
      case "name":
        return (a.name || "").localeCompare(b.name || "", undefined, { sensitivity: "base" });
      case "clips":
        return (b.clips?.length ?? 0) - (a.clips?.length ?? 0);
      case "score":
        return (topScore(b) ?? -1) - (topScore(a) ?? -1);
      case "updated":
      default:
        return lastActivity(b) - lastActivity(a);
    }
  };
  return jobs
    .map((job, index) => ({ job, index }))
    .sort((a, b) => {
      const pin = Number(isPinned(b.job, localPins)) - Number(isPinned(a.job, localPins));
      return pin || compare(a.job, b.job) || a.index - b.index;
    })
    .map((x) => x.job);
}

/** Non-empty buckets in calendar order, keeping each bucket's incoming order. */
export function groupByTime(
  jobs: Job[],
  now: Date = new Date(),
): Array<{ bucket: TimeBucket; jobs: Job[] }> {
  const groups = new Map<TimeBucket, Job[]>();
  for (const job of jobs) {
    const bucket = timeBucket(lastActivity(job), now);
    groups.set(bucket, [...(groups.get(bucket) ?? []), job]);
  }
  return TIME_BUCKETS.filter((b) => groups.has(b)).map((bucket) => ({
    bucket,
    jobs: groups.get(bucket)!,
  }));
}

export function activeFilterCount(filters: ProjectFilters): number {
  return (Object.keys(DEFAULT_FILTERS) as Array<keyof ProjectFilters>).filter(
    (k) => k !== "sort" && filters[k] !== DEFAULT_FILTERS[k],
  ).length;
}

// ---------------------------------------------------------------------------
// Browser stores
// ---------------------------------------------------------------------------

const PINS_KEY = "clipping_pinned_projects";
const PRESET_KEY = "clipping_last_preset";
const VIEW_KEY = "clipping_projects_view";

function readJson<T>(key: string, fallback: T): T {
  if (typeof window === "undefined" || !window.localStorage) return fallback;
  try {
    const raw = window.localStorage.getItem(key);
    return raw ? (JSON.parse(raw) as T) : fallback;
  } catch {
    return fallback;
  }
}

function writeJson(key: string, value: unknown): void {
  if (typeof window === "undefined" || !window.localStorage) return;
  try {
    window.localStorage.setItem(key, JSON.stringify(value));
  } catch {
    // Storage full or disabled: pins/presets are conveniences, not data.
  }
}

/** Web pins (the web backend has no pin field). */
export function loadLocalPins(): Set<string> {
  const ids = readJson<unknown>(PINS_KEY, []);
  return new Set(Array.isArray(ids) ? ids.filter((x): x is string => typeof x === "string") : []);
}

export function saveLocalPins(pins: ReadonlySet<string>): void {
  writeJson(PINS_KEY, [...pins]);
}

export function loadViewMode(): ViewMode {
  return readJson<string>(VIEW_KEY, "grid") === "list" ? "list" : "grid";
}

export function saveViewMode(mode: ViewMode): void {
  writeJson(VIEW_KEY, mode);
}

/** The Studio options last used to start a project; Quick-create "Process" reuses them. */
export interface ProjectPreset {
  num_clips: number;
  min_len: number;
  max_len: number;
  aspect: string;
  layout: string;
  subtitles: boolean;
  remove_silence: boolean;
  show_title: boolean;
}

export const DEFAULT_PRESET: ProjectPreset = {
  num_clips: 5,
  min_len: 20,
  max_len: 60,
  aspect: "9:16",
  layout: "face",
  subtitles: true,
  remove_silence: true,
  show_title: true,
};

export function loadLastPreset(): ProjectPreset {
  const saved = readJson<Partial<ProjectPreset>>(PRESET_KEY, {});
  return { ...DEFAULT_PRESET, ...(saved && typeof saved === "object" ? saved : {}) };
}

export function saveLastPreset(preset: ProjectPreset): void {
  writeJson(PRESET_KEY, preset);
}

/**
 * Options for a quick-create run: the last preset, adjusted to what this machine can do
 * (no face tracking helper → center crop; no subtitle filter → no burned-in captions).
 */
export function quickCreateOptions(
  preset: ProjectPreset,
  caps: { face_tracking?: boolean; subtitles_supported?: boolean },
  instructions: string,
): Record<string, unknown> {
  return {
    ...preset,
    layout: preset.layout === "face" && caps.face_tracking === false ? "crop" : preset.layout,
    subtitles: preset.subtitles && caps.subtitles_supported !== false,
    instructions: instructions.trim().slice(0, 500),
  };
}

// ---------------------------------------------------------------------------
// Quick-create → Studio hand-off (a dropped File cannot travel through the URL)
// ---------------------------------------------------------------------------

export interface PendingSource {
  file?: File | null;
  path?: string | null;
  url?: string | null;
  instructions?: string;
}

let pendingSource: PendingSource | null = null;

export function setPendingSource(source: PendingSource | null): void {
  pendingSource = source;
}

/** Read once: the Studio form consumes it on mount. */
export function takePendingSource(): PendingSource | null {
  const source = pendingSource;
  pendingSource = null;
  return source;
}
