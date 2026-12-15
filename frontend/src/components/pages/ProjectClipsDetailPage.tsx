import { Link, useNavigate } from "@tanstack/react-router";
import { useState, useEffect, useRef } from "react";
import { toast } from "sonner";

import { PublishDialog } from "@/components/desktop/PublishDialog";
import { TranscriptPanel } from "@/components/desktop/TranscriptPanel";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { Toggle } from "@/components/studio/Toggle";
import { formatTimecode } from "@/lib/timecode";
import { useAuth } from "@/lib/auth-context";
import { useJobs } from "@/lib/jobs-context";
import { getMediaUrl, apiJobs, type Clip } from "@/lib/api";
import { useI18n } from "@/lib/i18n";
import { isTauri } from "@/lib/runtime";
import { buildSelectedAiHeaders } from "@/lib/settings";

type Filter = "all" | "viral" | "hook" | "broll";
type PanelTab = "hook" | "transcript";

const PANEL_TAB =
  "gap-1 rounded-full px-3 py-1 font-label-md text-label-md text-on-surface-variant hover:text-on-surface data-[state=active]:bg-surface data-[state=active]:text-on-surface data-[state=active]:shadow-xs focus-visible:ring-primary";

const CHIP_ON =
  "px-3 py-1.5 rounded-full bg-primary text-on-primary font-label-md text-label-md font-medium shadow-xs cursor-pointer";
const CHIP_OFF =
  "px-3 py-1.5 rounded-full bg-surface-container hover:bg-surface-container-high text-on-surface font-label-md text-label-md transition-colors cursor-pointer";

const CAPTION_STYLES = [
  {
    id: "gold",
    tag: "GOLD",
    name: "Hormozi Gold",
    chip: "bg-inverse-surface font-black text-tertiary-fixed uppercase",
  },
  {
    id: "clean",
    tag: "CLEAN",
    name: "Minimalist",
    chip: "bg-surface-container-highest font-medium text-on-surface",
  },
  { id: "cyber", tag: "CYBER", name: "Cyber Violet", chip: "bg-primary font-bold text-on-primary" },
] as const;

const ANCHORS = [
  { id: "speaker1", icon: "face", label: "Speaker 1: Keynote Speaker" },
  { id: "speaker2", icon: "group", label: "Speaker 2: Stage Moderator" },
  { id: "autopan", icon: "pan_tool_alt", label: "Auto-Pan Active Voice" },
] as const;

/** One project's clip studio (`/app/clips/$id`): preview, trim, rerender, export, publish. */
export function ProjectClipsDetailPage({ jobId }: { jobId: string }) {
  const navigate = useNavigate();
  const { t, locale } = useI18n();
  const { requireAuth } = useAuth();
  const { jobs, loading, setActiveJobId, retryJob, rerenderJob, cancelJob, publishClip } =
    useJobs();
  const desktop = isTauri();
  const activeJob = jobs.find((j) => j.id === jobId) ?? null;

  useEffect(() => {
    setActiveJobId(jobId);
  }, [jobId, setActiveJobId]);

  const [playing, setPlaying] = useState(false);
  const [filter, setFilter] = useState<Filter>("all");
  const [selectedClipId, setSelectedClipId] = useState<string | null>(null);
  const [exporting, setExporting] = useState(false);
  const [publishing, setPublishing] = useState(false);
  const [publishOpen, setPublishOpen] = useState(false);
  const [retrying, setRetrying] = useState(false);
  const [aspect, setAspect] = useState<"9:16" | "1:1">("9:16");
  const [captionStyle, setCaptionStyle] = useState<(typeof CAPTION_STYLES)[number]["id"]>("gold");
  const [emoji, setEmoji] = useState(true);
  const [highlightWord, setHighlightWord] = useState(true);
  const [anchor, setAnchor] = useState<(typeof ANCHORS)[number]["id"]>("speaker1");
  const [inMs, setInMs] = useState(0);
  const [outMs, setOutMs] = useState(30000);
  const [rendering, setRendering] = useState(false);
  // Until a tab is picked: the transcript while there are no clips yet, then the AI's reasons.
  const [pickedTab, setPickedTab] = useState<PanelTab | null>(null);

  const videoRef = useRef<HTMLVideoElement | null>(null);

  const clips: Clip[] = activeJob?.clips || [];

  // Determine active clip
  const selectedClip = clips.find((c) => c.id === selectedClipId) || clips[0] || null;

  useEffect(() => {
    if (selectedClip) {
      setSelectedClipId(selectedClip.id);
      setInMs(Math.round(selectedClip.start * 1000));
      setOutMs(Math.round(selectedClip.end * 1000));
    }
  }, [selectedClip]);

  const togglePlay = () => {
    if (!videoRef.current) return;
    if (videoRef.current.paused) {
      videoRef.current.play();
      setPlaying(true);
    } else {
      videoRef.current.pause();
      setPlaying(false);
    }
  };

  const isVisible = (clip: Clip) => {
    if (filter === "all") return true;
    if (filter === "viral") return (clip.score || 0) >= 80;
    if (filter === "hook") return !!clip.hook;
    if (filter === "broll") return true;
    return true;
  };

  const resetEdits = () => {
    if (!selectedClip) return;
    setAspect("9:16");
    setCaptionStyle("gold");
    setEmoji(true);
    setHighlightWord(true);
    setAnchor("speaker1");
    setInMs(Math.round(selectedClip.start * 1000));
    setOutMs(Math.round(selectedClip.end * 1000));
    toast.info(t.clips.toastReset);
  };

  const handleRerender = async () => {
    if (!activeJob || !selectedClip) return;
    if (!requireAuth(() => void handleRerenderRef.current())) return;
    setRendering(true);
    try {
      const trimmed =
        inMs !== Math.round(selectedClip.start * 1000) ||
        outMs !== Math.round(selectedClip.end * 1000);
      // Trim + format in one request, so the clip is rendered once with both changes.
      await rerenderJob(activeJob.id, {
        aspect,
        layout: (activeJob.options?.layout as string | undefined) || "face",
        subtitles: true,
        remove_silence: true,
        target_clip_ids: [selectedClip.id],
        ...(trimmed
          ? { clip_ranges: { [selectedClip.id]: { start: inMs / 1000, end: outMs / 1000 } } }
          : {}),
      });

      toast.success(t.clips.toastRerendered, {
        description: `${formatTimecode(inMs)} -> ${formatTimecode(outMs)} (${aspect})`,
      });
    } catch (err: unknown) {
      toast.error(err instanceof Error ? err.message : t.clips.toastRerenderFailed);
    } finally {
      setRendering(false);
    }
  };

  const handleBulkExport = async () => {
    if (!activeJob) return;
    setExporting(true);
    try {
      const saved = await apiJobs.exportAll(activeJob.id, activeJob.name);
      if (saved) {
        toast.success(desktop ? t.gallery.exportDone : t.clips.toastPreparingZip, {
          description: t.clips.toastZipDesc.replace("{count}", String(clips.length)),
        });
      }
    } catch (err: unknown) {
      toast.error(err instanceof Error ? err.message : t.clips.toastZipFailed);
    } finally {
      setTimeout(() => setExporting(false), 600);
    }
  };

  const handleOpenFolder = async () => {
    if (!activeJob) return;
    try {
      await apiJobs.openFolder(activeJob.id);
    } catch (err: unknown) {
      toast.error(err instanceof Error ? err.message : t.common.error);
    }
  };

  const handleStop = async () => {
    if (!activeJob) return;
    try {
      await cancelJob(activeJob.id);
      toast.success(t.gallery.stopped);
    } catch (err: unknown) {
      toast.error(err instanceof Error ? err.message : t.common.error);
    }
  };

  const handlePublish = async () => {
    if (!activeJob || !selectedClip) return;
    if (!requireAuth(() => void handlePublishRef.current())) return;
    if (desktop) {
      // Desktop: channels, text and timing are picked in a dialog; the core uploads and posts.
      setPublishOpen(true);
      return;
    }
    setPublishing(true);
    try {
      await publishClip(activeJob.id, selectedClip.id, ["buffer"], selectedClip.title);
      toast.success(t.clips.toastPublishQueued, {
        description: t.clips.toastPublishDesc,
      });
    } catch (err: unknown) {
      toast.error(err instanceof Error ? err.message : t.clips.toastPublishFailed);
    } finally {
      setPublishing(false);
    }
  };

  const handleRetryJob = async () => {
    if (!activeJob || retrying) return;
    if (!requireAuth(() => void handleRetryRef.current())) return;
    setRetrying(true);
    try {
      await retryJob(activeJob.id, desktop ? undefined : buildSelectedAiHeaders());
      toast.success(t.clips.toastRetryStarted);
    } catch (err: unknown) {
      toast.error(err instanceof Error ? err.message : t.clips.toastRetryFailed);
    } finally {
      setRetrying(false);
    }
  };

  // Signed-out users who click an action resume it after signing in (see requireAuth).
  const handleRerenderRef = useRef(handleRerender);
  const handlePublishRef = useRef(handlePublish);
  const handleRetryRef = useRef(handleRetryJob);
  handleRerenderRef.current = handleRerender;
  handlePublishRef.current = handlePublish;
  handleRetryRef.current = handleRetryJob;

  if (!activeJob) {
    if (loading) {
      return (
        <div
          className="flex min-h-[60vh] items-center justify-center p-8"
          aria-busy="true"
          aria-label={t.common.loading}
        >
          <span className="material-symbols-outlined text-[32px] text-primary motion-safe:animate-spin">
            progress_activity
          </span>
        </div>
      );
    }
    return (
      <div className="flex flex-col items-center justify-center min-h-[60vh] p-8 text-center">
        <div className="w-16 h-16 rounded-2xl bg-surface-container flex items-center justify-center text-primary shadow-xs mb-4">
          <span className="material-symbols-outlined text-[36px]">search_off</span>
        </div>
        <h2 className="font-headline-sm text-headline-sm text-on-surface font-semibold">
          {t.project.notFoundTitle}
        </h2>
        <p className="font-body-md text-body-md text-on-surface-variant max-w-md mt-1 mb-6">
          {t.project.notFoundDesc}
        </p>
        <button
          onClick={() => navigate({ to: "/app/clips" })}
          className="inline-flex items-center gap-2 px-6 py-2.5 rounded-full bg-primary hover:bg-primary/90 text-on-primary font-label-lg text-label-lg font-semibold shadow-md transition-all cursor-pointer"
        >
          <span className="material-symbols-outlined text-[20px]">arrow_back</span>
          <span>{t.project.backToProjects}</span>
        </button>
      </div>
    );
  }

  const isJobProcessing = activeJob.status !== "done" && activeJob.status !== "error";
  const videoSrc = selectedClip?.file
    ? getMediaUrl(activeJob.id, selectedClip.file)
    : activeJob.source
      ? getMediaUrl(activeJob.id, activeJob.source)
      : "";

  const panelTab: PanelTab = pickedTab ?? (clips.length ? "hook" : "transcript");
  const scoreChip = selectedClip?.score ? (
    <span className="px-2 py-0.5 rounded-full bg-primary-fixed text-on-primary-fixed text-xs font-bold shrink-0">
      {locale === "id" ? "Skor" : "Score"} {Math.round(selectedClip.score)}/100
    </span>
  ) : null;

  const hookBody =
    !selectedClip && activeJob.status === "error" ? (
      <div className="space-y-3">
        <div className="p-3 rounded-lg bg-error-container text-on-error-container text-xs leading-relaxed">
          <span className="font-semibold block mb-1">{t.clips.failed}</span>
          {activeJob.error || t.clips.errorFallback}
        </div>
        {activeJob.logs && activeJob.logs.length > 0 && (
          <div>
            <span className="text-xs uppercase font-bold text-on-surface-variant tracking-wider block mb-1">
              {t.clips.jobLogsTitle}
            </span>
            <div className="p-2.5 rounded-lg bg-surface-container text-[11px] font-mono text-on-surface-variant max-h-48 overflow-y-auto space-y-1">
              {activeJob.logs.slice(-8).map((log, idx) => (
                <div key={idx} className="break-words">
                  &gt; {log.line}
                </div>
              ))}
            </div>
          </div>
        )}
      </div>
    ) : (
      <>
        <div>
          <span className="text-xs uppercase font-bold text-on-surface-variant tracking-wider block mb-1">
            {locale === "id" ? "Judul Klip" : "Clip Title"}
          </span>
          <p className="text-sm font-semibold text-on-surface">
            {selectedClip?.title || (locale === "id" ? "Klip Tanpa Judul" : "Untitled Clip")}
          </p>
        </div>

        {selectedClip?.reason && (
          <div>
            <span className="text-xs uppercase font-bold text-on-surface-variant tracking-wider block mb-1">
              {locale === "id" ? "Alasan Viralitas" : "Virality Reason"}
            </span>
            <p className="text-xs text-on-surface-variant leading-relaxed bg-surface-container p-2.5 rounded-lg">
              {selectedClip.reason}
            </p>
          </div>
        )}

        {selectedClip?.hashtags && selectedClip.hashtags.length > 0 && (
          <div>
            <span className="text-xs uppercase font-bold text-on-surface-variant tracking-wider block mb-1">
              Hashtags
            </span>
            <div className="flex flex-wrap gap-1">
              {selectedClip.hashtags.map((h, i) => (
                <span
                  key={i}
                  className="px-2 py-0.5 rounded-md bg-surface-container-high text-primary font-mono text-xs"
                >
                  {h.startsWith("#") ? h : `#${h}`}
                </span>
              ))}
            </div>
          </div>
        )}
      </>
    );

  return (
    <>
      <div className="flex flex-col w-full">
        {/* Top Header */}
        <div className="w-full px-4 sm:px-space-md py-space-sm bg-surface-container-low shadow-xs">
          <div className="flex flex-col lg:flex-row lg:items-center justify-between gap-space-sm">
            <div className="flex flex-col gap-1 min-w-0">
              <nav
                aria-label="Breadcrumb"
                className="flex items-center gap-1.5 text-body-sm font-body-sm text-on-surface-variant min-w-0"
              >
                <Link
                  to="/app/clips"
                  className="inline-flex items-center gap-1 rounded-full -ml-1 px-1.5 py-0.5 hover:bg-surface-container-high hover:text-on-surface shrink-0"
                >
                  <span className="material-symbols-outlined text-[16px]" aria-hidden="true">
                    arrow_back
                  </span>
                  {t.project.backToProjects}
                </Link>
                <span aria-hidden="true">/</span>
                <span
                  aria-current="page"
                  className="font-medium text-on-surface truncate max-w-xs sm:max-w-md"
                >
                  {activeJob.name ||
                    t.clips.untitledProject.replace("{id}", activeJob.id.slice(-6))}
                </span>
              </nav>
              <div className="flex flex-wrap items-center gap-2.5">
                <h1 className="font-headline-sm text-headline-sm text-on-surface tracking-tight">
                  {t.clips.title}
                </h1>
                {isJobProcessing ? (
                  <span className="inline-flex items-center gap-1.5 px-3 py-1 rounded-full bg-secondary-container text-on-secondary-container font-label-md text-label-md font-medium shadow-xs">
                    <span className="w-2 h-2 rounded-full bg-primary animate-pulse"></span>
                    {activeJob.stage || activeJob.status} •{" "}
                    {Math.round((activeJob.progress || 0) * 100)}%
                  </span>
                ) : activeJob.status === "error" ? (
                  <span className="inline-flex items-center gap-1.5 px-3 py-1 rounded-full bg-error-container text-on-error-container font-label-md text-label-md font-medium shadow-xs">
                    <span className="w-2 h-2 rounded-full bg-red-500"></span>
                    {t.clips.failed}: {activeJob.error || t.clips.errorFallback}
                  </span>
                ) : (
                  <span className="inline-flex items-center gap-1.5 px-3 py-1 rounded-full bg-secondary-container text-on-secondary-container font-label-md text-label-md font-medium shadow-xs">
                    <span className="w-2 h-2 rounded-full bg-primary"></span>
                    {clips.length}{" "}
                    {clips.length === 1
                      ? t.clips.clipGeneratedSingular
                      : t.clips.clipGeneratedPlural}{" "}
                    • {activeJob.options?.aspect || "9:16"} {t.clips.verticalLabel}
                  </span>
                )}
              </div>
            </div>
            <div className="flex flex-wrap items-center justify-start sm:justify-end self-stretch lg:self-auto lg:ml-auto gap-2">
              {desktop && isJobProcessing && (
                <button
                  className="inline-flex items-center gap-1.5 px-4 py-2 rounded-full bg-surface-container hover:bg-surface-container-high text-on-surface text-label-md font-label-md transition-colors shadow-xs cursor-pointer"
                  type="button"
                  onClick={() => void handleStop()}
                >
                  <span className="material-symbols-outlined text-[18px] text-error">
                    stop_circle
                  </span>
                  <span>{t.project.stop}</span>
                </button>
              )}
              {desktop && (
                <button
                  className="inline-flex items-center gap-1.5 px-4 py-2 rounded-full bg-surface-container hover:bg-surface-container-high text-on-surface text-label-md font-label-md transition-colors shadow-xs cursor-pointer"
                  type="button"
                  onClick={() => void handleOpenFolder()}
                >
                  <span className="material-symbols-outlined text-[18px] text-primary">
                    folder_open
                  </span>
                  <span>{t.project.openFolder}</span>
                </button>
              )}
              <button
                className="inline-flex items-center gap-1.5 px-4 py-2 rounded-full bg-surface-container hover:bg-surface-container-high text-on-surface text-label-md font-label-md transition-colors shadow-xs cursor-pointer"
                type="button"
                onClick={() => navigate({ to: "/app" })}
              >
                <span className="material-symbols-outlined text-[18px] text-primary">replay</span>
                <span>{t.clips.newProject}</span>
              </button>
              <button
                className="inline-flex items-center gap-1.5 px-4 py-2 rounded-full bg-primary-fixed hover:bg-primary-fixed-dim text-on-primary-fixed font-label-md text-label-md transition-colors shadow-xs cursor-pointer disabled:opacity-50"
                type="button"
                disabled={publishing || clips.length === 0}
                onClick={handlePublish}
              >
                <span className="material-symbols-outlined text-[18px]">share</span>
                <span>{publishing ? t.clips.processing : t.clips.publishSocials}</span>
              </button>
              <button
                className="inline-flex items-center gap-1.5 px-5 py-2 rounded-full bg-primary hover:bg-primary/90 text-on-primary font-label-md text-label-md shadow-md hover:shadow-lg transition-all cursor-pointer disabled:opacity-50"
                type="button"
                disabled={exporting || clips.length === 0}
                onClick={() => void handleBulkExport()}
              >
                <span
                  className={`material-symbols-outlined text-[18px] ${exporting ? "animate-spin" : ""}`}
                >
                  {exporting ? "progress_activity" : "download_for_offline"}
                </span>
                <span>{exporting ? t.clips.processing : t.clips.downloadZip}</span>
              </button>
            </div>
          </div>
        </div>

        {/* Processing Banner (if in progress) */}
        {isJobProcessing && (
          <div className="mx-space-md mt-space-md p-space-md rounded-xl bg-surface-container-low border border-outline-variant/40 shadow-xs">
            <div className="flex items-center justify-between mb-2">
              <div className="flex items-center gap-2">
                <span className="material-symbols-outlined text-primary text-[22px] animate-spin">
                  progress_activity
                </span>
                <span className="font-title-sm text-title-sm font-semibold text-on-surface">
                  {activeJob.stage || t.clips.processingWithAi}
                </span>
              </div>
              <span className="font-mono text-primary font-bold text-sm">
                {Math.round((activeJob.progress || 0) * 100)}%
              </span>
            </div>
            <div className="w-full h-2.5 bg-surface-container-highest rounded-full overflow-hidden">
              <div
                className="h-full bg-primary transition-all duration-300 rounded-full"
                style={{ width: `${Math.max(5, Math.round((activeJob.progress || 0) * 100))}%` }}
              ></div>
            </div>
            {activeJob.logs && activeJob.logs.length > 0 && (
              <div className="mt-3 p-2.5 rounded-lg bg-surface-container text-xs font-mono text-on-surface-variant max-h-24 overflow-y-auto">
                {activeJob.logs.slice(-4).map((log, idx) => (
                  <div key={idx} className="truncate">
                    &gt; {log.line}
                  </div>
                ))}
              </div>
            )}
          </div>
        )}

        <div className="w-full px-4 sm:px-space-md py-space-md flex flex-col gap-space-md">
          {/* Master Video Player */}
          <div className="w-full bg-surface-container-low rounded-xl shadow-xs overflow-hidden flex flex-col">
            <div className="px-space-md py-2.5 bg-surface-container flex flex-wrap items-center justify-between gap-2">
              <div className="flex items-center gap-2">
                <span className="material-symbols-outlined text-primary text-[20px]">
                  smart_display
                </span>
                <span className="font-title-sm text-title-sm text-on-surface font-semibold">
                  {t.clips.masterPlayer}
                </span>
                <span className="px-2 py-0.5 rounded-sm text-label-sm font-label-sm bg-surface-container-highest text-on-surface-variant font-mono">
                  {selectedClip
                    ? `${formatTimecode(selectedClip.start * 1000)} - ${formatTimecode(selectedClip.end * 1000)}`
                    : "00:00.00"}
                </span>
              </div>
              <div className="flex items-center gap-2">
                <div className="flex items-center gap-1 px-2.5 py-1 rounded-full bg-surface text-on-surface text-label-sm font-label-sm shadow-xs">
                  <span
                    className={`w-2 h-2 rounded-full ${
                      selectedClip?.status === "error" ||
                      (!selectedClip && activeJob.status === "error")
                        ? "bg-red-500"
                        : "bg-primary"
                    }`}
                  ></span>
                  <span>
                    {selectedClip?.status === "ready"
                      ? t.clips.renderedReady
                      : selectedClip?.status === "error"
                        ? t.clips.failed
                        : selectedClip?.status ||
                          (activeJob.status === "error" ? t.clips.failed : t.clips.analyzing)}
                  </span>
                </div>
              </div>
            </div>
            <div className="grid grid-cols-1 xl:grid-cols-12 gap-0">
              <div className="xl:col-span-8 relative bg-inverse-surface aspect-video flex items-center justify-center overflow-hidden group">
                {videoSrc ? (
                  <video
                    ref={videoRef}
                    src={videoSrc}
                    className="w-full h-full object-contain"
                    controls
                    onPlay={() => setPlaying(true)}
                    onPause={() => setPlaying(false)}
                  />
                ) : activeJob.status === "error" ? (
                  <div className="flex flex-col items-center justify-center text-inverse-on-surface/90 p-6 text-center max-w-md">
                    <span className="material-symbols-outlined text-[48px] mb-2 text-red-400">
                      error
                    </span>
                    <p className="font-semibold text-sm">{t.clips.jobFailedTitle}</p>
                    <p className="text-xs text-inverse-on-surface/75 mt-1">
                      {activeJob.error || t.clips.errorFallback}
                    </p>
                  </div>
                ) : (
                  <div className="flex flex-col items-center justify-center text-inverse-on-surface/80 p-6 text-center">
                    <span className="material-symbols-outlined text-[48px] mb-2 text-primary-fixed">
                      movie
                    </span>
                    <p className="font-medium text-sm">{t.clips.previewAfterRender}</p>
                  </div>
                )}

                {/* Subtitle / Hook Overlay Preview */}
                {selectedClip?.hook && (
                  <div className="absolute top-4 inset-x-4 flex justify-center pointer-events-none">
                    <div className="px-3 py-1.5 rounded-lg bg-inverse-surface/80 backdrop-blur-md text-center max-w-md shadow-lg">
                      <p className="font-title-sm text-title-sm font-bold uppercase tracking-tight text-tertiary-fixed leading-tight drop-shadow-md">
                        &ldquo;{selectedClip.hook}&rdquo;
                      </p>
                    </div>
                  </div>
                )}
              </div>

              {/* Hook insight panel (+ the whole transcript on desktop) */}
              <div className="xl:col-span-4 bg-surface-container-low border-t xl:border-t-0 xl:border-l border-outline-variant/40 flex flex-col h-full min-h-0 max-h-[460px]">
                {desktop ? (
                  <Tabs
                    value={panelTab}
                    onValueChange={(v) => setPickedTab(v as PanelTab)}
                    className="flex min-h-0 flex-1 flex-col"
                  >
                    <div className="px-3 py-2 border-b border-outline-variant/40 flex items-center justify-between gap-2">
                      <TabsList className="h-auto bg-surface-container p-1 rounded-full">
                        <TabsTrigger value="hook" className={PANEL_TAB}>
                          <span
                            className="material-symbols-outlined text-[16px]"
                            aria-hidden="true"
                          >
                            psychology
                          </span>
                          {t.clips.aiHookReason}
                        </TabsTrigger>
                        <TabsTrigger value="transcript" className={PANEL_TAB}>
                          <span
                            className="material-symbols-outlined text-[16px]"
                            aria-hidden="true"
                          >
                            subject
                          </span>
                          {t.project.transcriptTab}
                        </TabsTrigger>
                      </TabsList>
                    </div>
                    <TabsContent
                      value="hook"
                      className="relative mt-0 flex-1 min-h-0 overflow-y-auto p-4 space-y-3"
                    >
                      {/* Beside the short "Clip title" label: the tab row has no room for it. */}
                      {scoreChip && <div className="absolute right-4 top-4">{scoreChip}</div>}
                      {hookBody}
                    </TabsContent>
                    <TabsContent value="transcript" className="mt-0 flex min-h-0 flex-1 flex-col">
                      <TranscriptPanel key={activeJob.id} job={activeJob} clip={selectedClip} />
                    </TabsContent>
                  </Tabs>
                ) : (
                  <>
                    <div className="px-4 py-3 border-b border-outline-variant/40 flex items-center justify-between">
                      <div className="flex items-center gap-2">
                        <span className="material-symbols-outlined text-primary text-[18px]">
                          psychology
                        </span>
                        <span className="font-title-sm text-title-sm font-semibold text-on-surface">
                          {t.clips.aiHookReason}
                        </span>
                      </div>
                      {scoreChip}
                    </div>
                    <div className="flex-1 overflow-y-auto p-4 space-y-3">{hookBody}</div>
                  </>
                )}
              </div>
            </div>
          </div>

          {/* Filter Bar */}
          <div className="flex flex-wrap items-center justify-between gap-3 bg-surface-container-low px-space-md py-3 rounded-xl shadow-xs">
            <div className="flex flex-wrap items-center gap-2">
              <span className="text-label-sm font-label-sm text-on-surface-variant font-medium mr-1">
                {locale === "id" ? "Filter Klip:" : "Filter Clips:"}
              </span>
              <button
                className={filter === "all" ? CHIP_ON : CHIP_OFF}
                onClick={() => setFilter("all")}
                type="button"
              >
                {locale === "id" ? `Semua Klip (${clips.length})` : `All Clips (${clips.length})`}
              </button>
              <button
                className={filter === "viral" ? CHIP_ON : CHIP_OFF}
                onClick={() => setFilter("viral")}
                type="button"
              >
                {locale === "id" ? "Viralitas Tinggi (80%+)" : "High Virality (80%+)"}
              </button>
              <button
                className={filter === "hook" ? CHIP_ON : CHIP_OFF}
                onClick={() => setFilter("hook")}
                type="button"
              >
                {locale === "id" ? "Sorotan Hook" : "Hook Highlights"}
              </button>
            </div>
            <div className="text-xs text-on-surface-variant font-medium">
              {locale === "id"
                ? `Menampilkan ${clips.filter(isVisible).length} dari ${clips.length} momen`
                : `Showing ${clips.filter(isVisible).length} of ${clips.length} moments`}
            </div>
          </div>

          {/* Clips Grid & Customizer */}
          <div className="grid grid-cols-1 lg:grid-cols-12 gap-space-md items-start">
            {/* Clips Grid */}
            <div className="lg:col-span-8">
              {clips.length === 0 ? (
                activeJob.status === "error" ? (
                  <div className="p-8 bg-surface-container-low rounded-2xl border border-outline-variant/40 flex flex-col items-center text-center gap-4">
                    <div className="w-12 h-12 rounded-2xl bg-error-container text-red-500 flex items-center justify-center">
                      <span className="material-symbols-outlined text-[28px]">error</span>
                    </div>
                    <div className="max-w-lg space-y-1.5">
                      <h2 className="font-title-md text-title-md font-semibold text-on-surface">
                        {t.clips.jobFailedTitle}
                      </h2>
                      <p className="text-sm text-on-surface-variant">
                        {activeJob.error || t.clips.errorFallback}
                      </p>
                    </div>
                    {activeJob.logs && activeJob.logs.length > 0 && (
                      <div className="w-full max-w-2xl text-left p-3 rounded-xl bg-surface-container text-xs font-mono text-on-surface-variant max-h-40 overflow-y-auto space-y-1">
                        {activeJob.logs.slice(-10).map((log, idx) => (
                          <div key={idx} className="break-words">
                            &gt; {log.line}
                          </div>
                        ))}
                      </div>
                    )}
                    <div className="flex flex-wrap items-center justify-center gap-2.5">
                      <button
                        type="button"
                        disabled={retrying}
                        onClick={handleRetryJob}
                        className="inline-flex items-center gap-1.5 px-4 py-2 rounded-full bg-primary text-on-primary text-label-md font-label-md font-medium hover:bg-primary/90 transition-colors cursor-pointer disabled:opacity-60"
                      >
                        <span
                          className={`material-symbols-outlined text-[18px] ${retrying ? "animate-spin" : ""}`}
                        >
                          {retrying ? "progress_activity" : "refresh"}
                        </span>
                        <span>{retrying ? t.clips.retryingJobBtn : t.clips.retryJobBtn}</span>
                      </button>
                      <button
                        type="button"
                        onClick={() => navigate({ to: "/app/settings" })}
                        className="inline-flex items-center gap-1.5 px-4 py-2 rounded-full bg-secondary-container text-on-secondary-container text-label-md font-label-md font-medium hover:bg-secondary-fixed transition-colors cursor-pointer"
                      >
                        <span className="material-symbols-outlined text-[18px]">settings</span>
                        <span>{t.clips.openSettingsBtn}</span>
                      </button>
                      <button
                        type="button"
                        onClick={() => navigate({ to: "/app" })}
                        className="inline-flex items-center gap-1.5 px-4 py-2 rounded-full bg-surface-container hover:bg-surface-container-high text-on-surface text-label-md font-label-md font-medium transition-colors cursor-pointer"
                      >
                        <span className="material-symbols-outlined text-[18px]">add_circle</span>
                        <span>{t.clips.tryNewProjectBtn}</span>
                      </button>
                    </div>
                  </div>
                ) : (
                  <div className="p-12 text-center bg-surface-container-low rounded-2xl">
                    <span className="material-symbols-outlined text-[36px] text-outline mb-2">
                      hourglass_empty
                    </span>
                    <p className="font-medium text-sm text-on-surface">
                      {t.clips.clipsPendingEmpty}
                    </p>
                  </div>
                )
              ) : (
                <div className="grid grid-cols-1 sm:grid-cols-2 gap-space-md">
                  {clips.filter(isVisible).map((clip, index) => {
                    const isSelected = clip.id === selectedClipId;
                    const durationSec = Math.round(clip.end - clip.start);
                    const clipDownloadUrl = clip.file ? getMediaUrl(activeJob.id, clip.file) : "";

                    return (
                      <div
                        key={clip.id}
                        role="button"
                        tabIndex={0}
                        aria-pressed={isSelected}
                        onClick={() => setSelectedClipId(clip.id)}
                        onKeyDown={(e) => {
                          if (e.key === "Enter") setSelectedClipId(clip.id);
                        }}
                        className={`group relative rounded-2xl p-3 flex flex-col gap-3 transition-all cursor-pointer ${
                          isSelected
                            ? "bg-surface-container shadow-md hover:shadow-lg ring-2 ring-primary/30"
                            : "bg-surface-container-low hover:shadow-md"
                        }`}
                      >
                        <div className="relative w-full aspect-[9/16] rounded-xl overflow-hidden bg-surface-dim flex items-center justify-center">
                          {clip.file ? (
                            <video
                              src={getMediaUrl(activeJob.id, clip.file)}
                              className="w-full h-full object-cover"
                              muted
                              playsInline
                            />
                          ) : (
                            <div className="flex flex-col items-center justify-center p-4 text-center">
                              <span className="material-symbols-outlined text-primary text-[32px] mb-1">
                                auto_awesome
                              </span>
                              <span className="text-xs text-on-surface-variant">
                                {clip.stage || clip.status}
                              </span>
                            </div>
                          )}

                          {/* Virality score badge */}
                          <div className="absolute top-2.5 left-2.5 right-2.5 flex items-center justify-between">
                            <div className="flex items-center gap-1 px-2 py-1 rounded-full bg-inverse-surface/85 backdrop-blur-md text-inverse-on-surface font-label-sm text-[11px] font-bold">
                              <span className="material-symbols-outlined text-primary-fixed text-[14px]">
                                bolt
                              </span>
                              <span>
                                {clip.score ? `${Math.round(clip.score)}/100` : "Score 90+"}
                              </span>
                            </div>
                            <span className="px-2 py-1 rounded-full bg-primary text-on-primary font-label-sm text-[11px] font-bold shadow-xs">
                              {t.clips.clipNumber.replace("{n}", String(index + 1))}
                            </span>
                          </div>

                          {/* Hook preview */}
                          {clip.hook && (
                            <div className="absolute inset-x-3 bottom-14 flex flex-col items-center text-center">
                              <span className="px-2 py-0.5 rounded-sm bg-surface/90 text-on-surface font-title-sm text-title-sm font-bold uppercase tracking-tight shadow-sm line-clamp-2">
                                &ldquo;{clip.hook}&rdquo;
                              </span>
                            </div>
                          )}

                          <div className="absolute bottom-2.5 left-2.5 right-2.5 flex items-center justify-between">
                            <span className="px-2 py-0.5 rounded-full bg-inverse-surface/80 backdrop-blur-md text-inverse-on-surface font-mono text-[11px]">
                              {durationSec}s
                            </span>
                            <div className="w-9 h-9 rounded-full bg-surface-container-high text-on-surface flex items-center justify-center shadow-sm group-hover:bg-primary group-hover:text-on-primary transition-colors">
                              <span className="material-symbols-outlined text-[20px]">
                                play_arrow
                              </span>
                            </div>
                          </div>
                        </div>

                        <div className="flex flex-col gap-2">
                          <div className="flex items-start justify-between gap-1">
                            <h2 className="font-title-md text-title-md font-bold text-on-surface line-clamp-1">
                              {clip.title}
                            </h2>
                            {isSelected && (
                              <span
                                className="w-2.5 h-2.5 rounded-full bg-primary mt-1.5 shrink-0"
                                title="Selected for Editor"
                              ></span>
                            )}
                          </div>
                          <div className="flex flex-wrap gap-1.5">
                            <span className="px-2 py-0.5 rounded-md bg-secondary-container text-on-secondary-container text-[11px] font-label-sm font-medium">
                              {clip.status === "ready" ? t.clips.ready : clip.status}
                            </span>
                            <span className="px-2 py-0.5 rounded-md bg-surface-container-high text-on-surface-variant text-[11px] font-label-sm">
                              {formatTimecode(clip.start * 1000)}
                            </span>
                          </div>
                          <div className="flex items-center justify-between pt-2">
                            <div className="flex items-center gap-1">
                              {clipDownloadUrl ? (
                                <a
                                  href={clipDownloadUrl}
                                  download
                                  className="px-3 py-1.5 rounded-full bg-primary text-on-primary text-label-sm font-label-sm font-medium hover:bg-primary/90 transition-colors inline-block"
                                  onClick={(e) => e.stopPropagation()}
                                >
                                  {t.clips.download}
                                </a>
                              ) : (
                                <button
                                  className="px-3 py-1.5 rounded-full bg-surface-container-high text-outline text-label-sm font-label-sm"
                                  disabled
                                  type="button"
                                >
                                  {t.clips.processingChip}
                                </button>
                              )}
                            </div>
                            <span className="text-xs text-on-surface-variant font-mono">
                              ID: {clip.id}
                            </span>
                          </div>
                        </div>
                      </div>
                    );
                  })}
                </div>
              )}
            </div>

            {/* Customizer Sidebar */}
            <div className="lg:col-span-4 flex flex-col gap-space-md">
              <div className="bg-surface-container-low rounded-2xl p-space-md shadow-xs flex flex-col gap-space-md sticky top-20">
                <div className="flex items-center justify-between pb-2">
                  <div className="flex items-center gap-2">
                    <span className="w-3 h-3 rounded-full bg-primary"></span>
                    <h2 className="font-title-md text-title-md font-bold text-on-surface">
                      {t.clips.customizerTitle}
                    </h2>
                  </div>
                  <span className="text-label-sm font-label-sm px-2 py-0.5 rounded-full bg-secondary-container text-on-secondary-container font-mono">
                    ID: {selectedClip?.id || "---"}
                  </span>
                </div>
                {!selectedClip && (
                  <p className="text-xs text-on-surface-variant">{t.clips.noClipSelectedHint}</p>
                )}
                <fieldset
                  disabled={!selectedClip}
                  className="flex flex-col gap-space-md border-0 p-0 m-0 min-w-0 disabled:opacity-50"
                >
                  <div className="flex flex-col gap-1.5">
                    <span className="text-label-sm font-label-sm font-medium text-on-surface-variant">
                      {t.clips.aspectRatioLabel}
                    </span>
                    <div className="grid grid-cols-2 p-1 rounded-xl bg-surface-container gap-1">
                      {(
                        [
                          { id: "9:16", icon: "smartphone", label: t.clips.aspectVertical },
                          { id: "1:1", icon: "crop_square", label: t.clips.aspectSquare },
                        ] as const
                      ).map((a) => (
                        <button
                          key={a.id}
                          aria-pressed={aspect === a.id}
                          onClick={() => setAspect(a.id)}
                          className={
                            aspect === a.id
                              ? "flex items-center justify-center gap-1.5 py-1.5 rounded-lg bg-surface text-on-surface font-label-sm text-label-sm font-bold shadow-xs cursor-pointer"
                              : "flex items-center justify-center gap-1.5 py-1.5 rounded-lg text-on-surface-variant hover:text-on-surface font-label-sm text-label-sm font-medium transition-colors cursor-pointer"
                          }
                          type="button"
                        >
                          <span
                            className={`material-symbols-outlined text-[16px] ${aspect === a.id ? "text-primary" : ""}`}
                          >
                            {a.icon}
                          </span>
                          <span>{a.label}</span>
                        </button>
                      ))}
                    </div>
                  </div>
                  <div className="flex flex-col gap-2">
                    <div className="flex items-center justify-between">
                      <span className="text-label-sm font-label-sm font-medium text-on-surface-variant">
                        {locale === "id"
                          ? "Tipografi Subtitle & Gerakan"
                          : "Caption Typography & Motion"}
                      </span>
                    </div>
                    <div className="grid grid-cols-3 gap-1.5 sm:gap-2">
                      {CAPTION_STYLES.map((c) => {
                        const active = captionStyle === c.id;
                        return (
                          <button
                            key={c.id}
                            type="button"
                            aria-pressed={active}
                            onClick={() => setCaptionStyle(c.id)}
                            className={`min-w-0 w-full overflow-hidden p-2 rounded-xl flex flex-col items-center gap-1 cursor-pointer transition-colors ${
                              active
                                ? "bg-surface-bright shadow-xs ring-1 ring-primary"
                                : "bg-surface-container hover:bg-surface-bright"
                            }`}
                          >
                            <span
                              className={`w-full py-1 rounded-sm text-center text-[10px] tracking-tight ${c.chip}`}
                            >
                              {c.tag}
                            </span>
                            <span
                              className={`w-full text-center text-[11px] font-label-sm truncate ${active ? "font-bold text-primary" : "text-on-surface-variant"}`}
                            >
                              {c.name}
                            </span>
                          </button>
                        );
                      })}
                    </div>
                    <div className="flex items-center justify-between p-2 rounded-lg bg-surface-container mt-1">
                      <span className="text-body-sm font-body-sm text-on-surface">
                        {locale === "id" ? "Sematkan Emoji Otomatis" : "Auto-Emoji Injection"}
                      </span>
                      <Toggle
                        size="sm"
                        checked={emoji}
                        onChange={setEmoji}
                        label={locale === "id" ? "Sematkan Emoji Otomatis" : "Auto-Emoji Injection"}
                      />
                    </div>
                    <div className="flex items-center justify-between p-2 rounded-lg bg-surface-container">
                      <span className="text-body-sm font-body-sm text-on-surface">
                        {locale === "id"
                          ? "Sorot Kata yang Sedang Diucapkan"
                          : "Highlight Active Spoken Word"}
                      </span>
                      <Toggle
                        size="sm"
                        checked={highlightWord}
                        onChange={setHighlightWord}
                        label={
                          locale === "id"
                            ? "Sorot Kata yang Sedang Diucapkan"
                            : "Highlight Active Spoken Word"
                        }
                      />
                    </div>
                  </div>
                  <div className="flex flex-col gap-2">
                    <span className="text-label-sm font-label-sm font-medium text-on-surface-variant">
                      {locale === "id"
                        ? "Titik Fokus Tracking Reframe"
                        : "Smart Reframe Tracking Anchor"}
                    </span>
                    <div className="flex flex-col gap-1.5" role="radiogroup">
                      {ANCHORS.map((a) => {
                        const active = anchor === a.id;
                        const anchorLabel =
                          locale === "id"
                            ? a.id === "speaker1"
                              ? "Pembicara 1: Pembicara Utama"
                              : a.id === "speaker2"
                                ? "Pembicara 2: Moderator"
                                : "Auto-Pan Suara Aktif"
                            : a.label;
                        return (
                          <button
                            key={a.id}
                            type="button"
                            role="radio"
                            aria-checked={active}
                            onClick={() => setAnchor(a.id)}
                            className={`flex items-center justify-between p-2 rounded-lg cursor-pointer transition-colors text-left ${
                              active
                                ? "bg-primary-fixed/40"
                                : "bg-surface-container hover:bg-surface-container-high"
                            }`}
                          >
                            <div className="flex items-center gap-2">
                              <span
                                className={`material-symbols-outlined text-[18px] ${active ? "text-primary" : "text-on-surface-variant"}`}
                              >
                                {a.icon}
                              </span>
                              <span
                                className={`text-label-sm font-label-sm ${active ? "font-bold text-on-primary-fixed" : "text-on-surface"}`}
                              >
                                {anchorLabel}
                              </span>
                            </div>
                            <span
                              className={`material-symbols-outlined text-[18px] ${active ? "text-primary" : "text-outline"}`}
                            >
                              {active ? "radio_button_checked" : "radio_button_unchecked"}
                            </span>
                          </button>
                        );
                      })}
                    </div>
                  </div>
                  <div className="flex flex-col gap-2">
                    <span className="text-label-sm font-label-sm font-medium text-on-surface-variant">
                      {locale === "id"
                        ? "Titik Potong & Geser Waktu"
                        : "Trim Points & Millisecond Nudge"}
                    </span>
                    <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
                      <div className="flex flex-col gap-1 bg-surface-container p-2 rounded-lg">
                        <span className="text-[10px] text-on-surface-variant uppercase font-medium">
                          {t.clips.inPoint}
                        </span>
                        <div className="flex items-center justify-between">
                          <button
                            className="w-6 h-6 rounded-sm bg-surface hover:bg-surface-bright text-on-surface font-bold text-xs cursor-pointer"
                            type="button"
                            aria-label="In point -1000 ms"
                            onClick={() => setInMs((v) => Math.max(0, v - 1000))}
                          >
                            -1s
                          </button>
                          <span className="font-mono text-xs font-bold text-primary">
                            {formatTimecode(inMs)}
                          </span>
                          <button
                            className="w-6 h-6 rounded-sm bg-surface hover:bg-surface-bright text-on-surface font-bold text-xs cursor-pointer"
                            type="button"
                            aria-label="In point +1000 ms"
                            onClick={() => setInMs((v) => v + 1000)}
                          >
                            +1s
                          </button>
                        </div>
                      </div>
                      <div className="flex flex-col gap-1 bg-surface-container p-2 rounded-lg">
                        <span className="text-[10px] text-on-surface-variant uppercase font-medium">
                          {t.clips.outPoint}
                        </span>
                        <div className="flex items-center justify-between">
                          <button
                            className="w-6 h-6 rounded-sm bg-surface hover:bg-surface-bright text-on-surface font-bold text-xs cursor-pointer"
                            type="button"
                            aria-label="Out point -1000 ms"
                            onClick={() => setOutMs((v) => Math.max(inMs + 1000, v - 1000))}
                          >
                            -1s
                          </button>
                          <span className="font-mono text-xs font-bold text-primary">
                            {formatTimecode(outMs)}
                          </span>
                          <button
                            className="w-6 h-6 rounded-sm bg-surface hover:bg-surface-bright text-on-surface font-bold text-xs cursor-pointer"
                            type="button"
                            aria-label="Out point +1000 ms"
                            onClick={() => setOutMs((v) => v + 1000)}
                          >
                            +1s
                          </button>
                        </div>
                      </div>
                    </div>
                  </div>
                  <div className="flex flex-col gap-2 pt-2">
                    <button
                      className="w-full py-2.5 rounded-full bg-primary hover:bg-primary/90 text-on-primary font-label-md text-label-md font-semibold shadow-md transition-all flex items-center justify-center gap-1.5 cursor-pointer disabled:opacity-50"
                      type="button"
                      disabled={rendering || !selectedClip}
                      onClick={handleRerender}
                    >
                      <span
                        className={`material-symbols-outlined text-[18px] ${rendering ? "animate-spin" : ""}`}
                      >
                        {rendering ? "progress_activity" : "movie_filter"}
                      </span>
                      <span>
                        {rendering
                          ? locale === "id"
                            ? "Merender Klip..."
                            : "Rendering Clip..."
                          : t.clips.rerenderBtn}
                      </span>
                    </button>
                    <button
                      className="w-full py-2 rounded-full bg-surface-container hover:bg-surface-container-high text-on-surface text-label-sm font-label-sm font-medium transition-colors cursor-pointer disabled:cursor-default"
                      type="button"
                      onClick={resetEdits}
                    >
                      {locale === "id" ? "Kembalikan ke Default AI" : "Reset Edits to AI Default"}
                    </button>
                  </div>
                </fieldset>
              </div>
            </div>
          </div>
        </div>
      </div>
      {desktop && activeJob && selectedClip && (
        <PublishDialog
          open={publishOpen}
          onOpenChange={setPublishOpen}
          job={activeJob}
          clip={selectedClip}
        />
      )}
    </>
  );
}
