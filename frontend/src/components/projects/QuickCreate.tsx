import { useNavigate } from "@tanstack/react-router";
import { useEffect, useMemo, useRef, useState, type DragEvent } from "react";
import { toast } from "sonner";

import { apiConfig, type StudioConfig } from "@/lib/api";
import { useAuth } from "@/lib/auth-context";
import { fileNameFromPath, isVideoPath, onDesktopFileDrop, pickVideoPath } from "@/lib/desktop";
import { useI18n } from "@/lib/i18n";
import { useJobs } from "@/lib/jobs-context";
import { loadLastPreset, quickCreateOptions, setPendingSource } from "@/lib/projects";
import { isTauri } from "@/lib/runtime";
import { buildSelectedAiHeaders } from "@/lib/settings";
import { cn } from "@/lib/utils";

const MAX_INSTRUCTIONS = 500;

function extensionOf(name: string): string {
  const dot = name.lastIndexOf(".");
  return dot >= 0 ? name.slice(dot).toLowerCase() : "";
}

function formatSize(bytes: number): string {
  if (bytes > 1024 ** 3) return `${(bytes / 1024 ** 3).toFixed(1)} GB`;
  return `${(bytes / 1024 ** 2).toFixed(1)} MB`;
}

/**
 * Gallery quick-create: a source (file or link) plus an optional instruction, then either
 * "Process" with the last Studio preset or hand everything to the full Studio form.
 */
export function QuickCreate() {
  const { t } = useI18n();
  const navigate = useNavigate();
  const { requireAuth } = useAuth();
  const { createJob } = useJobs();
  const desktop = isTauri();
  const fileInput = useRef<HTMLInputElement>(null);

  const [file, setFile] = useState<File | null>(null);
  const [path, setPath] = useState<string | null>(null);
  const [url, setUrl] = useState("");
  const [instructions, setInstructions] = useState("");
  const [dragging, setDragging] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [config, setConfig] = useState<StudioConfig | null>(null);
  const preset = useMemo(() => loadLastPreset(), []);

  useEffect(() => {
    let mounted = true;
    apiConfig
      .get()
      .then((cfg) => mounted && setConfig(cfg))
      .catch(() => {});
    return () => {
      mounted = false;
    };
  }, []);

  const unsupported = (name: string) =>
    t.gallery.unsupportedFile.replace("{ext}", extensionOf(name) || "?");

  const choosePath = (picked: string) => {
    if (!isVideoPath(picked)) {
      setError(unsupported(picked));
      return;
    }
    setPath(picked);
    setFile(null);
    setError(null);
  };

  // Desktop: the OS drop arrives as a window event carrying file paths.
  useEffect(() => {
    if (!desktop) return;
    let unsubscribe: (() => void) | undefined;
    let disposed = false;
    onDesktopFileDrop({
      onHover: setDragging,
      onDrop: (paths) => {
        const first = paths[0];
        if (first) choosePath(paths.find(isVideoPath) ?? first);
      },
    })
      .then((un) => {
        if (disposed) un();
        else unsubscribe = un;
      })
      .catch(() => {});
    return () => {
      disposed = true;
      unsubscribe?.();
    };
    // choosePath only touches state setters and translations.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [desktop]);

  const browse = async () => {
    if (desktop) {
      const picked = await pickVideoPath(t.gallery.sourceLabel).catch(() => null);
      if (picked) choosePath(picked);
      return;
    }
    fileInput.current?.click();
  };

  const onWebDrop = (e: DragEvent<HTMLDivElement>) => {
    if (desktop) return;
    e.preventDefault();
    setDragging(false);
    const dropped = e.dataTransfer.files?.[0];
    if (!dropped) return;
    if (!isVideoPath(dropped.name)) {
      setError(unsupported(dropped.name));
      return;
    }
    setFile(dropped);
    setPath(null);
    setError(null);
  };

  const clearSource = () => {
    setFile(null);
    setPath(null);
    setError(null);
  };

  const sourceName = file?.name ?? (path ? fileNameFromPath(path) : "");

  const validate = (): string | null => {
    if (file || path) return null;
    const trimmed = url.trim();
    if (!trimmed) return t.gallery.sourceRequired;
    try {
      const parsed = new URL(trimmed);
      if (parsed.protocol !== "http:" && parsed.protocol !== "https:") return t.gallery.invalidUrl;
    } catch {
      return t.gallery.invalidUrl;
    }
    return null;
  };

  const process = async () => {
    if (busy) return;
    const problem = validate();
    if (problem) {
      setError(problem);
      return;
    }
    // Signed out: open sign-in and continue this submission once it succeeds.
    if (!requireAuth(() => void processRef.current())) return;
    setBusy(true);
    setError(null);
    try {
      await createJob({
        file,
        path,
        url: file || path ? null : url.trim(),
        options: quickCreateOptions(preset, config ?? {}, instructions),
        ...(desktop
          ? {}
          : {
              headers: buildSelectedAiHeaders(
                config ? { provider: config.provider, model: config.model } : undefined,
              ),
            }),
      });
      toast.success(t.gallery.processStarted);
      clearSource();
      setUrl("");
      setInstructions("");
    } catch (err) {
      setError(err instanceof Error && err.message ? err.message : t.common.error);
    } finally {
      setBusy(false);
    }
  };
  const processRef = useRef(process);
  processRef.current = process;

  const goToStudio = () => {
    setPendingSource({ file, path, url: url.trim() || null, instructions });
    navigate({ to: "/app" });
  };

  const presetSummary = [
    preset.aspect,
    (preset.num_clips === 1 ? t.gallery.clipCountOne : t.gallery.clipCount).replace(
      "{count}",
      String(preset.num_clips),
    ),
    `${preset.min_len}–${preset.max_len}s`,
  ].join(" • ");

  return (
    <section
      aria-labelledby="quick-create-title"
      className="rounded-xl bg-surface-container-low p-space-md shadow-xs"
    >
      <div className="flex flex-wrap items-baseline justify-between gap-x-4 gap-y-1">
        <h2
          id="quick-create-title"
          className="font-title-md text-title-md font-medium text-on-surface"
        >
          {t.gallery.quickTitle}
        </h2>
        <p className="text-body-sm text-on-surface-variant">{t.gallery.quickSubtitle}</p>
      </div>

      <div className="mt-space-sm grid items-stretch gap-space-sm lg:grid-cols-[minmax(0,1.15fr)_minmax(0,1fr)_auto]">
        <div
          data-testid="quick-dropzone"
          onDragOver={(e) => {
            if (desktop) return;
            e.preventDefault();
            setDragging(true);
          }}
          onDragLeave={() => !desktop && setDragging(false)}
          onDrop={onWebDrop}
          className={cn(
            "flex min-h-[92px] flex-col justify-center gap-2 rounded-lg border-2 border-dashed px-3 py-2.5 transition-colors",
            dragging
              ? "border-primary bg-primary-fixed/40"
              : "border-outline-variant/70 bg-surface-container-lowest",
          )}
        >
          <label htmlFor="quick-source-url" className="sr-only">
            {t.gallery.sourceLabel}
          </label>
          {sourceName ? (
            <div className="flex min-w-0 items-center gap-2">
              <span
                className="material-symbols-outlined shrink-0 text-[20px] text-primary"
                aria-hidden="true"
              >
                movie
              </span>
              <span className="min-w-0 flex-1">
                <span
                  className="block truncate text-sm font-medium text-on-surface"
                  title={path ?? sourceName}
                >
                  {sourceName}
                </span>
                <span className="block text-xs text-on-surface-variant">
                  {file ? `${formatSize(file.size)} • ` : ""}
                  {t.upload.readyToProcess}
                </span>
              </span>
              <button
                type="button"
                onClick={clearSource}
                aria-label={t.gallery.removeSource}
                className="flex h-8 w-8 shrink-0 items-center justify-center rounded-full text-on-surface-variant hover:bg-surface-container-high hover:text-on-surface"
              >
                <span className="material-symbols-outlined text-[18px]" aria-hidden="true">
                  close
                </span>
              </button>
            </div>
          ) : (
            <div className="flex min-w-0 items-center gap-2">
              <span
                className="material-symbols-outlined shrink-0 text-[20px] text-outline"
                aria-hidden="true"
              >
                link
              </span>
              <input
                id="quick-source-url"
                type="url"
                inputMode="url"
                autoComplete="off"
                value={url}
                onChange={(e) => {
                  setUrl(e.target.value);
                  if (error) setError(null);
                }}
                onKeyDown={(e) => {
                  if (e.key === "Enter") void process();
                }}
                placeholder={t.gallery.urlPlaceholder}
                className="min-w-0 flex-1 bg-transparent text-body-md text-on-surface outline-hidden placeholder:text-outline"
              />
              <button
                type="button"
                onClick={() => void browse()}
                className="shrink-0 rounded-full bg-surface-container px-3 py-1.5 text-label-md font-medium text-on-surface transition-colors hover:bg-surface-container-high"
              >
                {t.gallery.browse}
              </button>
            </div>
          )}
          <p className="text-xs text-outline">
            {dragging ? t.gallery.dropActive : t.gallery.dropPrompt}
          </p>
          {!desktop && (
            <input
              ref={fileInput}
              type="file"
              accept="video/mp4,video/quicktime,video/x-matroska,video/webm,.mov,.mkv,.mp4,.m4v,.webm"
              className="sr-only"
              tabIndex={-1}
              onChange={(e) => {
                const picked = e.target.files?.[0];
                e.target.value = "";
                if (!picked) return;
                if (!isVideoPath(picked.name)) {
                  setError(unsupported(picked.name));
                  return;
                }
                setFile(picked);
                setPath(null);
                setError(null);
              }}
            />
          )}
        </div>

        <div className="flex min-w-0 flex-col gap-1">
          <div className="flex items-center justify-between">
            <label
              htmlFor="quick-instructions"
              className="text-label-sm font-medium text-on-surface-variant"
            >
              {t.gallery.queryLabel}
            </label>
            <span className="text-label-sm text-outline tabular-nums">
              {instructions.length}/{MAX_INSTRUCTIONS}
            </span>
          </div>
          <textarea
            id="quick-instructions"
            rows={2}
            maxLength={MAX_INSTRUCTIONS}
            value={instructions}
            onChange={(e) => setInstructions(e.target.value)}
            placeholder={t.gallery.queryPlaceholder}
            className="min-h-[64px] w-full flex-1 resize-none rounded-lg bg-surface-container px-3 py-2 text-body-md text-on-surface outline-hidden transition-colors placeholder:text-outline hover:bg-surface-container-high focus:bg-surface-container-lowest focus:ring-1 focus:ring-primary"
          />
        </div>

        <div className="flex flex-row-reverse items-stretch gap-2 lg:flex-col lg:justify-end">
          <button
            type="button"
            id="quick-process-btn"
            onClick={() => void process()}
            disabled={busy}
            className="flex min-h-11 flex-1 items-center justify-center gap-1.5 rounded-full bg-primary px-5 text-label-md font-medium text-on-primary shadow-xs transition-colors hover:bg-primary/90 disabled:cursor-default disabled:opacity-60 lg:flex-initial"
          >
            <span
              className={cn(
                "material-symbols-outlined text-[18px]",
                busy && "motion-safe:animate-spin",
              )}
              aria-hidden="true"
            >
              {busy ? "progress_activity" : "bolt"}
            </span>
            {busy ? t.gallery.processing : t.gallery.process}
          </button>
          <button
            type="button"
            onClick={goToStudio}
            className="flex min-h-11 flex-1 items-center justify-center gap-1.5 rounded-full bg-surface-container px-5 text-label-md font-medium text-on-surface transition-colors hover:bg-surface-container-high lg:flex-initial"
          >
            <span className="material-symbols-outlined text-[18px]" aria-hidden="true">
              tune
            </span>
            {t.gallery.goToStudio}
          </button>
        </div>
      </div>

      {error && (
        <p
          role="alert"
          className="mt-space-sm flex items-center gap-2 rounded-lg bg-error-container px-3 py-2 text-xs text-on-error-container"
        >
          <span className="material-symbols-outlined text-[18px]" aria-hidden="true">
            error
          </span>
          {error}
        </p>
      )}
      <p className="mt-2 text-xs text-outline">
        {t.gallery.processHint.replace("{preset}", presetSummary)}
      </p>
    </section>
  );
}
