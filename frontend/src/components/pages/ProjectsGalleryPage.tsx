import { Link } from "@tanstack/react-router";
import { useEffect, useMemo, useRef, useState } from "react";

import { Dropdown, type DropdownOption } from "@/components/studio/Dropdown";
import { ProjectCard, ProjectCardSkeleton, ProjectRow } from "@/components/projects/ProjectCard";
import { QuickCreate } from "@/components/projects/QuickCreate";
import { useProjectActions } from "@/components/projects/useProjectActions";
import type { Job } from "@/lib/api";
import { useI18n } from "@/lib/i18n";
import { useJobs } from "@/lib/jobs-context";
import {
  activeFilterCount,
  AGENT_IDS,
  DEFAULT_FILTERS,
  filterProjects,
  groupByTime,
  isPinned,
  loadViewMode,
  projectState,
  saveViewMode,
  sortProjects,
  TIME_BUCKETS,
  type ProjectFilters,
  type SortKey,
  type StatusFilter,
  type ViewMode,
} from "@/lib/projects";
import { isTauri } from "@/lib/runtime";
import { cn } from "@/lib/utils";

const ASPECTS = ["9:16", "1:1", "4:5", "16:9"] as const;
const STATUS_FILTERS: StatusFilter[] = ["all", "ready", "processing", "failed", "pinned"];
const SORTS: SortKey[] = ["updated", "newest", "name", "clips", "score"];
const GRID = "grid grid-cols-1 gap-3 sm:grid-cols-2 md:grid-cols-3 lg:grid-cols-4 xl:grid-cols-5";

const CHIP_ON = "bg-secondary-container text-on-secondary-container font-semibold";
const CHIP_OFF =
  "bg-surface-container text-on-surface-variant hover:bg-surface-container-high hover:text-on-surface";

function isMacLike(): boolean {
  return (
    typeof navigator !== "undefined" &&
    /Mac|iPhone|iPad/.test(navigator.platform || navigator.userAgent)
  );
}

export function ProjectsGalleryPage() {
  const { t } = useI18n();
  const { jobs, loading, localPins } = useJobs();
  const actions = useProjectActions();
  const desktop = isTauri();
  const [filters, setFilters] = useState<ProjectFilters>(DEFAULT_FILTERS);
  const [view, setView] = useState<ViewMode>(() => loadViewMode());
  const searchRef = useRef<HTMLInputElement>(null);

  // Cmd/Ctrl + K focuses search from anywhere on the page.
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        searchRef.current?.focus();
        searchRef.current?.select();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  const update = <K extends keyof ProjectFilters>(key: K, value: ProjectFilters[K]) =>
    setFilters((prev) => ({ ...prev, [key]: value }));

  const changeView = (mode: ViewMode) => {
    setView(mode);
    saveViewMode(mode);
  };

  const visible = useMemo(
    () => sortProjects(filterProjects(jobs, filters, localPins), filters.sort, localPins),
    [jobs, filters, localPins],
  );

  const statusCounts = useMemo(() => {
    const counts: Record<StatusFilter, number> = {
      all: jobs.length,
      ready: 0,
      processing: 0,
      failed: 0,
      pinned: 0,
    };
    for (const job of jobs) {
      const state = projectState(job);
      if (state === "ready") counts.ready += 1;
      else if (state === "failed") counts.failed += 1;
      else counts.processing += 1;
      if (isPinned(job, localPins)) counts.pinned += 1;
    }
    return counts;
  }, [jobs, localPins]);

  // Recency sorts read best as Pinned / Today / Yesterday / ... sections.
  const sections = useMemo((): Array<{ key: string; label: string | null; jobs: Job[] }> => {
    const timeSorted = filters.sort === "updated" || filters.sort === "newest";
    if (!timeSorted || filters.time !== "all" || filters.status === "pinned") {
      return [{ key: "all", label: null, jobs: visible }];
    }
    const pinned = visible.filter((j) => isPinned(j, localPins));
    const rest = visible.filter((j) => !isPinned(j, localPins));
    return [
      ...(pinned.length ? [{ key: "pinned", label: t.gallery.pinnedGroup, jobs: pinned }] : []),
      ...groupByTime(rest).map((g) => ({
        key: g.bucket,
        label: t.gallery.time[g.bucket],
        jobs: g.jobs,
      })),
    ];
  }, [visible, filters.sort, filters.time, filters.status, localPins, t]);

  const sortOptions: DropdownOption<SortKey>[] = SORTS.map((s) => ({
    value: s,
    label: t.gallery.sort[s],
  }));
  const sourceOptions: DropdownOption<ProjectFilters["source"]>[] = [
    { value: "all", label: t.gallery.sourceAll },
    { value: "upload", label: t.gallery.sourceUpload },
    { value: "url", label: t.gallery.sourceUrl },
  ];
  const aspectOptions: DropdownOption[] = [
    { value: "all", label: t.gallery.aspectAll },
    ...ASPECTS.map((a) => ({ value: a, label: a })),
  ];
  const agentOptions: DropdownOption[] = [
    { value: "all", label: t.gallery.agentAll },
    ...AGENT_IDS.map((a) => ({ value: a, label: a })),
  ];
  const filtered = activeFilterCount(filters) > 0;
  const shortcut = isMacLike() ? "⌘K" : "Ctrl K";

  let content;
  if (loading && jobs.length === 0) {
    content = (
      <div className={GRID} aria-busy="true" aria-label={t.gallery.loading}>
        {Array.from({ length: 10 }, (_, i) => (
          <ProjectCardSkeleton key={i} />
        ))}
      </div>
    );
  } else if (jobs.length === 0) {
    content = (
      <div className="rounded-xl bg-surface-container-low px-space-md py-space-lg">
        <h3 className="font-title-md text-title-md font-medium text-on-surface">
          {t.gallery.emptyTitle}
        </h3>
        <p className="mt-1 text-body-md text-on-surface-variant">{t.gallery.emptyDesc}</p>
        <ol className="mt-space-sm grid gap-2 sm:grid-cols-3">
          {t.gallery.emptySteps.map((step, i) => (
            <li
              key={step}
              className="flex items-start gap-2 rounded-lg bg-surface-container px-3 py-2.5"
            >
              <span className="flex h-6 w-6 shrink-0 items-center justify-center rounded-full bg-primary-fixed text-xs font-bold text-on-primary-fixed">
                {i + 1}
              </span>
              <span className="text-body-sm text-on-surface">{step}</span>
            </li>
          ))}
        </ol>
        <div className="mt-space-md flex flex-wrap gap-2">
          <Link
            to="/app/settings"
            className="inline-flex items-center gap-1.5 rounded-full bg-surface-container px-4 py-2 text-label-md font-medium text-on-surface hover:bg-surface-container-high"
          >
            <span className="material-symbols-outlined text-[18px]" aria-hidden="true">
              smart_toy
            </span>
            {t.gallery.checkAgents}
          </Link>
          <Link
            to="/app"
            className="inline-flex items-center gap-1.5 rounded-full bg-surface-container px-4 py-2 text-label-md font-medium text-on-surface hover:bg-surface-container-high"
          >
            <span className="material-symbols-outlined text-[18px]" aria-hidden="true">
              movie_creation
            </span>
            {t.gallery.openStudio}
          </Link>
        </div>
      </div>
    );
  } else if (visible.length === 0) {
    const q = filters.query.trim();
    content = (
      <div className="flex flex-col items-center rounded-xl bg-surface-container-low px-space-md py-space-xl text-center">
        <span className="material-symbols-outlined text-[32px] text-outline" aria-hidden="true">
          search_off
        </span>
        <h3 className="mt-2 font-title-sm text-title-sm font-medium text-on-surface">
          {q ? t.gallery.filteredTitle.replace("{query}", q) : t.gallery.filteredTitleNoQuery}
        </h3>
        <p className="mt-1 text-body-sm text-on-surface-variant">{t.gallery.filteredDesc}</p>
        <button
          type="button"
          onClick={() => setFilters({ ...DEFAULT_FILTERS, sort: filters.sort })}
          className="mt-space-sm rounded-full bg-primary px-4 py-2 text-label-md font-medium text-on-primary hover:bg-primary/90"
        >
          {t.gallery.clearFilters}
        </button>
      </div>
    );
  } else {
    content = (
      <div className="flex flex-col gap-space-md">
        {sections.map((section) => (
          <section key={section.key} aria-label={section.label ?? t.gallery.libraryLabel}>
            {section.label && (
              <h3 className="mb-2 flex items-center gap-2 text-label-md font-semibold text-on-surface-variant">
                {section.label}
                <span className="font-normal text-outline">{section.jobs.length}</span>
              </h3>
            )}
            {view === "grid" ? (
              <div className={GRID}>
                {section.jobs.map((job) => (
                  <ProjectCard
                    key={job.id}
                    job={job}
                    pinned={isPinned(job, localPins)}
                    actions={actions}
                  />
                ))}
              </div>
            ) : (
              <ul className="flex flex-col gap-0.5">
                {section.jobs.map((job) => (
                  <ProjectRow
                    key={job.id}
                    job={job}
                    pinned={isPinned(job, localPins)}
                    actions={actions}
                  />
                ))}
              </ul>
            )}
          </section>
        ))}
      </div>
    );
  }

  return (
    <div className="mx-auto flex w-full max-w-[1720px] flex-col gap-space-lg px-4 pb-space-xl pt-space-md sm:px-space-lg">
      <header className="flex flex-wrap items-end justify-between gap-2">
        <div className="min-w-0">
          <h1 className="font-headline-sm text-headline-sm font-normal tracking-tight text-on-surface sm:font-headline-md sm:text-headline-md">
            {t.gallery.pageTitle}
          </h1>
          <p className="mt-0.5 max-w-2xl text-body-md text-on-surface-variant">
            {t.gallery.pageSubtitle}
          </p>
        </div>
        <span className="text-label-md text-outline">
          {t.gallery.projectCount.replace("{count}", String(jobs.length))}
        </span>
      </header>

      <QuickCreate />

      <section aria-label={t.gallery.libraryLabel} className="flex flex-col gap-space-sm">
        <div className="flex flex-col gap-2">
          <div className="flex flex-wrap items-center gap-2">
            <div className="relative flex min-w-[220px] flex-1 items-center rounded-full bg-surface-container-low px-3 focus-within:ring-2 focus-within:ring-primary">
              <span
                className="material-symbols-outlined text-[20px] text-outline"
                aria-hidden="true"
              >
                search
              </span>
              <label htmlFor="project-search" className="sr-only">
                {t.gallery.searchLabel}
              </label>
              <input
                ref={searchRef}
                id="project-search"
                type="search"
                value={filters.query}
                onChange={(e) => update("query", e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Escape" && filters.query) {
                    e.preventDefault();
                    update("query", "");
                  }
                }}
                placeholder={t.gallery.searchPlaceholder}
                className="h-10 min-w-0 flex-1 bg-transparent px-2 text-body-md text-on-surface outline-hidden placeholder:text-outline"
              />
              <kbd className="hidden shrink-0 rounded border border-outline-variant px-1.5 py-0.5 font-sans text-[11px] text-outline sm:inline">
                {shortcut}
              </kbd>
            </div>
            <div className="w-44">
              <Dropdown
                aria-label={t.gallery.sortLabel}
                icon="sort"
                tone="container"
                value={filters.sort}
                onValueChange={(v) => update("sort", v)}
                options={sortOptions}
              />
            </div>
            <div
              className="flex items-center gap-0.5 rounded-full bg-surface-container p-1"
              role="group"
            >
              {(["grid", "list"] as const).map((mode) => (
                <button
                  key={mode}
                  type="button"
                  aria-pressed={view === mode}
                  aria-label={mode === "grid" ? t.gallery.viewGrid : t.gallery.viewList}
                  title={mode === "grid" ? t.gallery.viewGrid : t.gallery.viewList}
                  onClick={() => changeView(mode)}
                  className={cn(
                    "flex h-8 w-8 items-center justify-center rounded-full transition-colors",
                    view === mode
                      ? "bg-surface text-primary shadow-xs"
                      : "text-on-surface-variant hover:text-on-surface",
                  )}
                >
                  <span className="material-symbols-outlined text-[18px]" aria-hidden="true">
                    {mode === "grid" ? "grid_view" : "view_list"}
                  </span>
                </button>
              ))}
            </div>
          </div>

          <div className="flex flex-wrap items-center gap-2">
            <div className="flex flex-wrap gap-1">
              {STATUS_FILTERS.map((s) => (
                <button
                  key={s}
                  type="button"
                  aria-pressed={filters.status === s}
                  onClick={() => update("status", s)}
                  className={cn(
                    "rounded-full px-3 py-1.5 text-label-md transition-colors",
                    filters.status === s ? CHIP_ON : CHIP_OFF,
                  )}
                >
                  {t.gallery.status[s]}
                  <span className="ml-1 tabular-nums text-outline">{statusCounts[s]}</span>
                </button>
              ))}
            </div>
            <span
              className="mx-1 hidden h-5 w-px bg-outline-variant/60 md:block"
              aria-hidden="true"
            />
            <div className="flex flex-wrap gap-1">
              {(["all", ...TIME_BUCKETS] as const).map((bucket) => (
                <button
                  key={bucket}
                  type="button"
                  aria-pressed={filters.time === bucket}
                  onClick={() => update("time", bucket)}
                  className={cn(
                    "rounded-full px-3 py-1.5 text-label-md transition-colors",
                    filters.time === bucket ? CHIP_ON : CHIP_OFF,
                  )}
                >
                  {t.gallery.time[bucket]}
                </button>
              ))}
            </div>
            <div className="flex flex-wrap items-center gap-2">
              <div className="w-36">
                <Dropdown
                  aria-label={t.gallery.sourceFilter}
                  tone="container"
                  value={filters.source}
                  onValueChange={(v) => update("source", v)}
                  options={sourceOptions}
                />
              </div>
              <div className="w-32">
                <Dropdown
                  aria-label={t.gallery.aspectFilter}
                  tone="container"
                  value={filters.aspect}
                  onValueChange={(v) => update("aspect", v)}
                  options={aspectOptions}
                />
              </div>
              {desktop && (
                <div className="w-32">
                  <Dropdown
                    aria-label={t.gallery.agentFilter}
                    tone="container"
                    value={filters.agent}
                    onValueChange={(v) => update("agent", v)}
                    options={agentOptions}
                  />
                </div>
              )}
              {filtered && (
                <button
                  type="button"
                  onClick={() => setFilters({ ...DEFAULT_FILTERS, sort: filters.sort })}
                  className="rounded-full px-3 py-1.5 text-label-md font-medium text-primary hover:bg-primary-fixed/40"
                >
                  {t.gallery.clearFilters}
                </button>
              )}
            </div>
          </div>
        </div>

        {content}
      </section>
    </div>
  );
}
