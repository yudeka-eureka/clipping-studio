import { beforeEach, describe, expect, it } from "vitest";

import type { Job } from "@/lib/api";
import {
  DEFAULT_FILTERS,
  DEFAULT_PRESET,
  activeFilterCount,
  filterProjects,
  formatDuration,
  groupByTime,
  loadLastPreset,
  loadLocalPins,
  matchesQuery,
  projectState,
  quickCreateOptions,
  saveLastPreset,
  saveLocalPins,
  setPendingSource,
  sortProjects,
  takePendingSource,
  timeBucket,
  topScore,
} from "@/lib/projects";

// Wednesday 2026-12-09 15:00 local time.
const NOW = new Date(2026, 11, 9, 15, 0, 0);
const at = (y: number, m: number, d: number, h = 12) => new Date(y, m, d, h).getTime() / 1000;

function job(overrides: Partial<Job> & { id: string }): Job {
  return {
    name: overrides.id,
    source_type: "upload",
    created_at: at(2026, 11, 9),
    status: "done",
    stage: "",
    progress: 1,
    error: null,
    clips: [],
    logs: [],
    options: { aspect: "9:16" },
    ...overrides,
  } as Job;
}

function clip(score: number | null, extra: Record<string, unknown> = {}) {
  return {
    id: Math.random().toString(16).slice(2, 10),
    title: "",
    start: 0,
    end: 10,
    hook: "",
    reason: "",
    score,
    hashtags: [],
    status: "ready",
    progress: 1,
    error: null,
    file: null,
    srt: null,
    vtt: null,
    ...extra,
  } as Job["clips"][number];
}

describe("time buckets", () => {
  it("uses local calendar days, Monday weeks and calendar months", () => {
    expect(timeBucket(at(2026, 11, 9, 0), NOW)).toBe("today");
    expect(timeBucket(at(2026, 11, 8, 23), NOW)).toBe("yesterday");
    expect(timeBucket(at(2026, 11, 7, 9), NOW)).toBe("week"); // Monday of this week
    expect(timeBucket(at(2026, 11, 6, 9), NOW)).toBe("month"); // last Sunday, still December
    expect(timeBucket(at(2026, 10, 30), NOW)).toBe("older");
  });

  it("groups non-empty buckets in calendar order", () => {
    const jobs = [
      job({ id: "old", created_at: at(2025, 1, 1) }),
      job({ id: "today", created_at: at(2026, 11, 9) }),
      job({ id: "yday", created_at: at(2026, 11, 8) }),
    ];
    expect(groupByTime(jobs, NOW).map((g) => [g.bucket, g.jobs.map((j) => j.id)])).toEqual([
      ["today", ["today"]],
      ["yesterday", ["yday"]],
      ["older", ["old"]],
    ]);
  });

  it("prefers updated_at over created_at", () => {
    const j = job({ id: "a", created_at: at(2025, 1, 1), updated_at: at(2026, 11, 9) });
    expect(groupByTime([j], NOW)[0]?.bucket).toBe("today");
  });
});

describe("search and filters", () => {
  const jobs = [
    job({
      id: "podcast",
      name: "Founder Podcast Ep 12",
      summary: "Talks about pricing",
      clips: [clip(94, { title: "Why we raised prices", hashtags: ["#saas"] })],
    }),
    job({
      id: "webinar",
      name: "Webinar",
      source_type: "url",
      source_url: "https://youtu.be/xyz",
      status: "error",
    }),
    job({
      id: "live",
      name: "Live stream",
      status: "rendering",
      options: { aspect: "16:9" },
      ai_agent_id: "claude",
    }),
  ];

  it("searches title, link, summary and clip text with all terms required", () => {
    expect(matchesQuery(jobs[0]!, "pricing founder")).toBe(true);
    expect(matchesQuery(jobs[0]!, "#SAAS")).toBe(true);
    expect(matchesQuery(jobs[1]!, "youtu.be")).toBe(true);
    expect(matchesQuery(jobs[0]!, "pricing webinar")).toBe(false);
    expect(matchesQuery(jobs[0]!, "   ")).toBe(true);
  });

  it("filters by status, source, aspect, agent and pins", () => {
    const ids = (f: Partial<typeof DEFAULT_FILTERS>, pins = new Set<string>()) =>
      filterProjects(jobs, { ...DEFAULT_FILTERS, ...f }, pins, NOW).map((j) => j.id);
    expect(ids({ status: "failed" })).toEqual(["webinar"]);
    expect(ids({ status: "processing" })).toEqual(["live"]);
    expect(ids({ status: "ready" })).toEqual(["podcast"]);
    expect(ids({ source: "url" })).toEqual(["webinar"]);
    expect(ids({ aspect: "16:9" })).toEqual(["live"]);
    expect(ids({ agent: "claude" })).toEqual(["live"]);
    expect(ids({ status: "pinned" }, new Set(["webinar"]))).toEqual(["webinar"]);
    expect(ids({ time: "older" })).toEqual([]);
  });

  it("counts active filters without the sort key", () => {
    expect(activeFilterCount(DEFAULT_FILTERS)).toBe(0);
    expect(activeFilterCount({ ...DEFAULT_FILTERS, sort: "name" })).toBe(0);
    expect(activeFilterCount({ ...DEFAULT_FILTERS, query: "x", status: "failed" })).toBe(2);
  });
});

describe("sorting and derived values", () => {
  it("keeps pinned projects first, then sorts by the chosen key", () => {
    const jobs = [
      job({ id: "b", name: "Beta", created_at: 3, clips: [clip(50)] }),
      job({ id: "a", name: "alpha", created_at: 1, clips: [clip(90), clip(10)] }),
      job({ id: "c", name: "Gamma", created_at: 2, is_pinned: true }),
    ];
    expect(sortProjects(jobs, "name").map((j) => j.id)).toEqual(["c", "a", "b"]);
    expect(sortProjects(jobs, "newest").map((j) => j.id)).toEqual(["c", "b", "a"]);
    expect(sortProjects(jobs, "clips").map((j) => j.id)).toEqual(["c", "a", "b"]);
    expect(sortProjects(jobs, "score").map((j) => j.id)).toEqual(["c", "a", "b"]);
  });

  it("derives state, top score and duration labels", () => {
    expect(projectState(job({ id: "x", status: "queued" }))).toBe("queued");
    expect(projectState(job({ id: "x", status: "transcribing" }))).toBe("processing");
    expect(projectState(job({ id: "x", clips: [clip(1, { status: "rendering" })] }))).toBe(
      "processing",
    );
    expect(topScore(job({ id: "x", clips: [clip(null), clip(71), clip(88)] }))).toBe(88);
    expect(topScore(job({ id: "x" }))).toBeNull();
    expect(formatDuration(2538)).toBe("42:18");
    expect(formatDuration(3723)).toBe("1:02:03");
    expect(formatDuration(undefined)).toBe("--:--");
  });
});

describe("browser stores", () => {
  beforeEach(() => window.localStorage.clear());

  it("persists web pins and the last preset", () => {
    saveLocalPins(new Set(["a", "b"]));
    expect([...loadLocalPins()].sort()).toEqual(["a", "b"]);
    expect(loadLastPreset()).toEqual(DEFAULT_PRESET);
    saveLastPreset({ ...DEFAULT_PRESET, aspect: "1:1", num_clips: 3 });
    expect(loadLastPreset()).toMatchObject({ aspect: "1:1", num_clips: 3, layout: "face" });
  });

  it("adapts quick-create options to missing capabilities", () => {
    const opts = quickCreateOptions(
      DEFAULT_PRESET,
      { face_tracking: false, subtitles_supported: false },
      "  hooks  ",
    );
    expect(opts).toMatchObject({ layout: "crop", subtitles: false, instructions: "hooks" });
    expect(quickCreateOptions(DEFAULT_PRESET, {}, "")).toMatchObject({
      layout: "face",
      subtitles: true,
    });
  });

  it("hands a pending source to the Studio exactly once", () => {
    setPendingSource({ url: "https://youtu.be/a", instructions: "x" });
    expect(takePendingSource()).toEqual({ url: "https://youtu.be/a", instructions: "x" });
    expect(takePendingSource()).toBeNull();
  });
});
