import { Link } from "@tanstack/react-router";
import { useEffect, useState } from "react";

import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { getMediaUrl, type Job } from "@/lib/api";
import { useI18n } from "@/lib/i18n";
import { formatDuration, projectState, topScore, type ProjectState } from "@/lib/projects";
import { cn } from "@/lib/utils";

import type { ProjectActions } from "./useProjectActions";

const STATE_STYLE: Record<ProjectState, { className: string; icon: string }> = {
  ready: { className: "bg-primary-fixed text-on-primary-fixed", icon: "check_circle" },
  processing: {
    className: "bg-secondary-container text-on-secondary-container",
    icon: "progress_activity",
  },
  queued: { className: "bg-surface-container-highest text-on-surface-variant", icon: "schedule" },
  failed: { className: "bg-error-container text-on-error-container", icon: "error" },
};

/**
 * Card-perimeter progress: a rounded-rect stroke that starts at the top-left corner and runs
 * clockwise as `progress` goes 0 → 1. Queued (no percentage yet) shows a dimmed full outline.
 */
export function ProgressBorder({ progress, queued }: { progress: number; queued: boolean }) {
  const pct = Math.round(Math.max(0, Math.min(1, progress || 0)) * 100);
  const geometry = { width: "calc(100% - 2px)", height: "calc(100% - 2px)" };
  return (
    <svg
      aria-hidden="true"
      data-testid="progress-border"
      className="pointer-events-none absolute inset-0 h-full w-full overflow-visible"
    >
      <rect
        x="1"
        y="1"
        rx="12"
        ry="12"
        fill="none"
        strokeWidth={2}
        style={geometry}
        className={cn(
          queued ? "stroke-outline-variant motion-safe:animate-pulse" : "stroke-primary/15",
        )}
      />
      {!queued && (
        <rect
          x="1"
          y="1"
          rx="12"
          ry="12"
          fill="none"
          pathLength={100}
          strokeWidth={2.5}
          strokeLinecap="round"
          strokeDasharray="100 100"
          strokeDashoffset={100 - pct}
          style={geometry}
          className="stroke-primary transition-[stroke-dashoffset] duration-500 ease-out"
        />
      )}
    </svg>
  );
}

function StatePill({ job, pinned }: { job: Job; pinned: boolean }) {
  const { t } = useI18n();
  const state = projectState(job);
  const style = STATE_STYLE[state];
  const pct = Math.round((job.progress || 0) * 100);
  return (
    <span className="flex items-center gap-1">
      <span
        className={cn(
          "inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-semibold shadow-xs",
          style.className,
        )}
      >
        <span
          className={cn(
            "material-symbols-outlined text-[13px]",
            state === "processing" && "motion-safe:animate-spin",
          )}
          aria-hidden="true"
        >
          {style.icon}
        </span>
        {t.gallery.state[state]}
        {state === "processing" && <span className="tabular-nums">· {pct}%</span>}
      </span>
      {pinned && (
        <span
          className="inline-flex h-5 w-5 items-center justify-center rounded-full bg-surface-container-lowest text-primary shadow-xs"
          title={t.gallery.status.pinned}
        >
          <span className="material-symbols-outlined text-[13px]" aria-hidden="true">
            push_pin
          </span>
          <span className="sr-only">{t.gallery.status.pinned}</span>
        </span>
      )}
    </span>
  );
}

function ProjectCover({ job }: { job: Job }) {
  const src = job.thumbnail ? getMediaUrl(job.id, job.thumbnail) : "";
  const [failed, setFailed] = useState(false);
  useEffect(() => setFailed(false), [src]);

  if (!src || failed) {
    return (
      <div className="flex h-full w-full items-center justify-center bg-gradient-to-br from-surface-container-high to-surface-container-highest">
        <span className="material-symbols-outlined text-[28px] text-outline" aria-hidden="true">
          {job.source_type === "url" ? "link" : "movie"}
        </span>
      </div>
    );
  }
  return (
    <img
      src={src}
      alt=""
      loading="lazy"
      decoding="async"
      onError={() => setFailed(true)}
      className="h-full w-full object-cover"
    />
  );
}

function SourceChip({ job }: { job: Job }) {
  const { t } = useI18n();
  const aspect = (job.options?.aspect as string | undefined) || "9:16";
  return (
    <span className="inline-flex items-center gap-1 rounded-full bg-surface-container-lowest/90 px-2 py-0.5 text-[11px] font-medium text-on-surface shadow-xs">
      {aspect}
      <span className="text-outline" aria-hidden="true">
        |
      </span>
      <span
        className="material-symbols-outlined text-[13px] text-on-surface-variant"
        aria-hidden="true"
      >
        {job.source_type === "url" ? "link" : "upload_file"}
      </span>
      <span className="sr-only">
        {job.source_type === "url" ? t.gallery.sourceUrl : t.gallery.sourceUpload}
      </span>
    </span>
  );
}

function Tags({ job }: { job: Job }) {
  const { t } = useI18n();
  const count = job.clips?.length ?? 0;
  const score = topScore(job);
  if (count === 0 && score === null) return null;
  return (
    <div className="mt-1.5 flex flex-wrap gap-1">
      {count > 0 && (
        <span className="rounded-full bg-surface-container-high px-2 py-0.5 text-[11px] font-medium text-on-surface-variant">
          {(count === 1 ? t.gallery.clipCountOne : t.gallery.clipCount).replace(
            "{count}",
            String(count),
          )}
        </span>
      )}
      {score !== null && (
        <span className="rounded-full bg-primary-fixed px-2 py-0.5 text-[11px] font-semibold text-on-primary-fixed">
          {t.gallery.topScore.replace("{score}", String(Math.round(score)))}
        </span>
      )}
    </div>
  );
}

export function ProjectMenu({
  job,
  pinned,
  actions,
  className,
}: {
  job: Job;
  pinned: boolean;
  actions: ProjectActions;
  className?: string;
}) {
  const { t } = useI18n();
  const [confirmDelete, setConfirmDelete] = useState(false);
  const title = job.name || t.gallery.untitled;
  const state = projectState(job);
  const hasReadyClips = (job.clips ?? []).some((c) => c.status === "ready");

  return (
    <>
      <DropdownMenu>
        <DropdownMenuTrigger asChild>
          <button
            type="button"
            aria-label={t.gallery.menuLabel.replace("{name}", title)}
            className={cn(
              "flex h-8 w-8 shrink-0 items-center justify-center rounded-full text-on-surface-variant transition-colors hover:bg-surface-container-high hover:text-on-surface focus-visible:outline-2 focus-visible:outline-primary",
              className,
            )}
          >
            <span className="material-symbols-outlined text-[20px]" aria-hidden="true">
              more_vert
            </span>
          </button>
        </DropdownMenuTrigger>
        <DropdownMenuContent align="end" className="w-52">
          <DropdownMenuItem onSelect={() => actions.open(job)}>
            <span className="material-symbols-outlined text-[18px]">open_in_new</span>
            {t.gallery.openProject}
          </DropdownMenuItem>
          <DropdownMenuItem onSelect={() => void actions.togglePin(job, pinned)}>
            <span className="material-symbols-outlined text-[18px]">
              {pinned ? "keep_off" : "keep"}
            </span>
            {pinned ? t.gallery.unpin : t.gallery.pin}
          </DropdownMenuItem>
          {state === "failed" && (
            <DropdownMenuItem onSelect={() => actions.retry(job)}>
              <span className="material-symbols-outlined text-[18px]">refresh</span>
              {t.gallery.retry}
            </DropdownMenuItem>
          )}
          {hasReadyClips && (
            <DropdownMenuItem onSelect={() => void actions.download(job)}>
              <span className="material-symbols-outlined text-[18px]">download</span>
              {t.gallery.downloadAll}
            </DropdownMenuItem>
          )}
          {actions.desktop && (
            <DropdownMenuItem onSelect={() => void actions.openFolder(job)}>
              <span className="material-symbols-outlined text-[18px]">folder_open</span>
              {t.gallery.openFolder}
            </DropdownMenuItem>
          )}
          {actions.desktop && (state === "processing" || state === "queued") && (
            <DropdownMenuItem onSelect={() => void actions.stop(job)}>
              <span className="material-symbols-outlined text-[18px]">stop_circle</span>
              {t.gallery.stop}
            </DropdownMenuItem>
          )}
          <DropdownMenuSeparator />
          <DropdownMenuItem
            onSelect={() => setConfirmDelete(true)}
            className="text-error focus:text-error"
          >
            <span className="material-symbols-outlined text-[18px]">delete</span>
            {t.gallery.delete}
          </DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenu>
      <AlertDialog open={confirmDelete} onOpenChange={setConfirmDelete}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>{t.gallery.deleteTitle.replace("{name}", title)}</AlertDialogTitle>
            <AlertDialogDescription>{t.gallery.deleteDesc}</AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>{t.common.cancel}</AlertDialogCancel>
            <AlertDialogAction
              onClick={() => void actions.remove(job)}
              className="bg-error text-on-error hover:bg-error/90"
            >
              {t.gallery.deleteConfirm}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </>
  );
}

interface ProjectItemProps {
  job: Job;
  pinned: boolean;
  actions: ProjectActions;
}

export function ProjectCard({ job, pinned, actions }: ProjectItemProps) {
  const { t } = useI18n();
  const state = projectState(job);
  const active = state === "processing" || state === "queued";
  const title = job.name || t.gallery.untitled;

  return (
    <article
      data-testid="project-card"
      className="group relative flex min-w-0 flex-col rounded-xl bg-surface-container-low transition-colors hover:bg-surface-container focus-within:bg-surface-container"
    >
      <Link
        to="/app/clips/$id"
        params={{ id: job.id }}
        tabIndex={-1}
        aria-hidden="true"
        className="relative block aspect-video overflow-hidden rounded-t-xl bg-surface-container-high"
      >
        <ProjectCover job={job} />
        <span className="absolute left-2 top-2">
          <StatePill job={job} pinned={pinned} />
        </span>
        <span className="absolute right-2 top-2">
          <SourceChip job={job} />
        </span>
      </Link>
      <div className="flex items-start gap-1 px-2.5 pb-2.5 pt-2">
        <div className="min-w-0 flex-1">
          <h3 className="text-[13px] font-medium leading-snug text-on-surface">
            <Link
              to="/app/clips/$id"
              params={{ id: job.id }}
              title={title}
              className="line-clamp-2 break-words rounded-sm outline-hidden hover:underline focus-visible:ring-2 focus-visible:ring-primary"
            >
              {title}
            </Link>
          </h3>
          <p className="mt-0.5 text-xs tabular-nums text-on-surface-variant">
            {formatDuration(job.meta?.duration)}
          </p>
          <Tags job={job} />
        </div>
        <ProjectMenu job={job} pinned={pinned} actions={actions} className="-mr-1" />
      </div>
      {active && <ProgressBorder progress={job.progress} queued={state === "queued"} />}
    </article>
  );
}

export function ProjectRow({ job, pinned, actions }: ProjectItemProps) {
  const { t, locale } = useI18n();
  const state = projectState(job);
  const active = state === "processing" || state === "queued";
  const title = job.name || t.gallery.untitled;
  const when = new Date((job.updated_at ?? job.created_at) * 1000);

  return (
    <li
      data-testid="project-row"
      className="relative flex items-center gap-3 rounded-xl px-2 py-2 transition-colors hover:bg-surface-container focus-within:bg-surface-container"
    >
      <Link
        to="/app/clips/$id"
        params={{ id: job.id }}
        tabIndex={-1}
        aria-hidden="true"
        className="relative block aspect-video w-24 shrink-0 overflow-hidden rounded-lg bg-surface-container-high sm:w-28"
      >
        <ProjectCover job={job} />
        {active && (
          <span className="absolute inset-x-0 bottom-0 h-1 bg-black/20">
            <span
              className="block h-full bg-primary transition-[width] duration-500"
              style={{ width: `${Math.round((job.progress || 0) * 100)}%` }}
            />
          </span>
        )}
      </Link>
      <div className="min-w-0 flex-1">
        <Link
          to="/app/clips/$id"
          params={{ id: job.id }}
          title={title}
          className="line-clamp-1 break-all text-sm font-medium text-on-surface outline-hidden hover:underline focus-visible:ring-2 focus-visible:ring-primary"
        >
          {title}
        </Link>
        <p className="mt-0.5 flex flex-wrap items-center gap-x-2 text-xs text-on-surface-variant">
          <span className="tabular-nums">{formatDuration(job.meta?.duration)}</span>
          <span aria-hidden="true">•</span>
          <span>{(job.options?.aspect as string | undefined) || "9:16"}</span>
          {(job.clips?.length ?? 0) > 0 && (
            <>
              <span aria-hidden="true">•</span>
              <span>
                {(job.clips.length === 1 ? t.gallery.clipCountOne : t.gallery.clipCount).replace(
                  "{count}",
                  String(job.clips.length),
                )}
              </span>
            </>
          )}
          {topScore(job) !== null && (
            <>
              <span aria-hidden="true">•</span>
              <span className="font-semibold text-primary">
                {t.gallery.topScore.replace("{score}", String(Math.round(topScore(job)!)))}
              </span>
            </>
          )}
        </p>
      </div>
      <span className="hidden sm:block">
        <StatePill job={job} pinned={pinned} />
      </span>
      <time
        dateTime={when.toISOString()}
        className="hidden w-24 shrink-0 text-right text-xs tabular-nums text-outline md:block"
      >
        {when.toLocaleDateString(locale === "id" ? "id-ID" : "en-US", {
          day: "numeric",
          month: "short",
        })}
      </time>
      <ProjectMenu job={job} pinned={pinned} actions={actions} />
    </li>
  );
}

export function ProjectCardSkeleton() {
  return (
    <div aria-hidden="true" className="flex flex-col rounded-xl bg-surface-container-low">
      <div className="aspect-video rounded-t-xl bg-surface-container-high motion-safe:animate-pulse" />
      <div className="space-y-2 px-2.5 pb-3 pt-2.5">
        <div className="h-3 w-4/5 rounded bg-surface-container-high motion-safe:animate-pulse" />
        <div className="h-3 w-1/3 rounded bg-surface-container-high motion-safe:animate-pulse" />
        <div className="h-4 w-1/2 rounded-full bg-surface-container-high motion-safe:animate-pulse" />
      </div>
    </div>
  );
}
