import { Link, useNavigate } from "@tanstack/react-router";
import { useEffect, useRef, useState, type DragEvent } from "react";
import { toast } from "sonner";

import { Dropdown } from "@/components/studio/Dropdown";
import { Toggle } from "@/components/studio/Toggle";
import { Slider } from "@/components/ui/slider";
import { ApiError, apiConfig } from "@/lib/api";
import { useAuth } from "@/lib/auth-context";
import { fileNameFromPath, isVideoPath, onDesktopFileDrop, pickVideoPath } from "@/lib/desktop";
import { MCP_AGENT, desktopApi, usableAgents, type AgentScan } from "@/lib/desktop-api";
import { useJobs } from "@/lib/jobs-context";
import { useI18n } from "@/lib/i18n";
import { saveLastPreset, takePendingSource } from "@/lib/projects";
import { languageLabel } from "@/lib/languages";
import { isTauri } from "@/lib/runtime";
import { buildSelectedAiHeaders, loadSelectedAiConfig, saveSelectedAiConfig } from "@/lib/settings";

type CaptionStyleId = "hormozi" | "clean" | "cyber" | "karaoke";

const RATIOS = [
  { id: "9:16", box: "w-6 h-9" },
  { id: "16:9", box: "w-9 h-6" },
  { id: "1:1", box: "w-7 h-7" },
  { id: "4:5", box: "w-6 h-8" },
] as const;

const STRATEGIES = [
  { id: "viral", icon: "bolt" },
  { id: "tutorial", icon: "school" },
  { id: "story", icon: "forum" },
  { id: "humor", icon: "sentiment_very_satisfied" },
] as const;

const TAB_ON =
  "px-3 sm:px-4 py-1.5 rounded-full bg-surface text-primary font-label-md text-label-md font-medium shadow-xs transition-all flex items-center gap-1.5 whitespace-nowrap cursor-pointer";
const TAB_OFF =
  "px-3 sm:px-4 py-1.5 rounded-full text-on-surface-variant hover:text-on-surface font-label-md text-label-md font-medium transition-all flex items-center gap-1.5 whitespace-nowrap cursor-pointer";

type ProcessState = "idle" | "running" | "done";

/** Desktop: language codes the core accepts, with its English labels as a naming fallback. */
type LanguageChoices = { spoken: string[]; subtitle: string[]; labels: Record<string, string> };

/** Radix Select items cannot have an empty value, so "same as the video" gets its own. */
const SAME_LANGUAGE = "same";

const MIN_CLIPS = 1;
const MAX_CLIPS = 30;
const MAX_INSTRUCTIONS = 500;
const DEFAULT_JOB_COOLDOWN_SECONDS = 15;
const JOB_COOLDOWN_STORAGE_KEY = "clipping_job_cooldown_until";

function getStoredCooldownRemaining(): number {
  if (typeof window === "undefined" || !window.localStorage) return 0;
  try {
    const raw = window.localStorage.getItem(JOB_COOLDOWN_STORAGE_KEY);
    if (!raw) return 0;
    const until = Number(raw);
    if (!Number.isFinite(until)) return 0;
    const rem = Math.ceil((until - Date.now()) / 1000);
    if (rem <= 0) {
      window.localStorage.removeItem(JOB_COOLDOWN_STORAGE_KEY);
      return 0;
    }
    return rem;
  } catch {
    return 0;
  }
}

function storeCooldownSeconds(seconds: number): void {
  if (typeof window === "undefined" || !window.localStorage || seconds <= 0) return;
  try {
    window.localStorage.setItem(JOB_COOLDOWN_STORAGE_KEY, String(Date.now() + seconds * 1000));
  } catch {
    // Ignore storage quota errors.
  }
}

const DURATION_STEPS = [10, 15, 20, 25, 30, 35, 40, 45, 50, 55, 60, 70, 80, 90, 100, 110, 120];
const VIRALITY_STEPS = [50, 60, 70, 80, 85, 90, 95];

function getDurationIndex(sec: number) {
  const idx = DURATION_STEPS.indexOf(sec);
  if (idx !== -1) return idx;
  return DURATION_STEPS.reduce(
    (prev, curr, i) => (Math.abs(curr - sec) < Math.abs(DURATION_STEPS[prev] - sec) ? i : prev),
    0,
  );
}

function getViralityIndex(pct: number) {
  const idx = VIRALITY_STEPS.indexOf(pct);
  if (idx !== -1) return idx;
  return VIRALITY_STEPS.reduce(
    (prev, curr, i) => (Math.abs(curr - pct) < Math.abs(VIRALITY_STEPS[prev] - pct) ? i : prev),
    0,
  );
}

function clampClips(n: number) {
  if (!Number.isFinite(n)) return MIN_CLIPS;
  return Math.min(MAX_CLIPS, Math.max(MIN_CLIPS, Math.round(n)));
}

function formatSize(bytes: number) {
  if (bytes > 1024 ** 3) return `${(bytes / 1024 ** 3).toFixed(1)} GB`;
  return `${(bytes / 1024 ** 2).toFixed(1)} MB`;
}

function getAspectRatioLabel(width: number, height: number): string {
  if (!width || !height) return "";
  const gcd = (a: number, b: number): number => (b === 0 ? a : gcd(b, a % b));
  const d = gcd(width, height);
  const rw = width / d;
  const rh = height / d;
  if (rw <= 20 && rh <= 20) {
    return `${rw}:${rh}`;
  }
  return `${(width / height).toFixed(2)}:1`;
}

function getClosestAspect(width: number, height: number): string {
  if (width <= 0 || height <= 0) return "9:16";
  const r = width / height;
  const targets = [
    { id: "9:16", ratio: 9 / 16 },
    { id: "1:1", ratio: 1 / 1 },
    { id: "4:5", ratio: 4 / 5 },
    { id: "16:9", ratio: 16 / 9 },
  ];
  let closest = "9:16";
  let minDiff = Infinity;
  for (const t of targets) {
    const diff = Math.abs(r - t.ratio);
    if (diff < minDiff) {
      minDiff = diff;
      closest = t.id;
    }
  }
  return closest;
}

export function UploadPage() {
  const navigate = useNavigate();
  const { createJob, setActiveJobId } = useJobs();
  const { requireAuth } = useAuth();
  const { t, locale } = useI18n();
  const desktop = isTauri();
  const fileInput = useRef<HTMLInputElement>(null);
  const [source, setSource] = useState<"file" | "url">("file");
  const [file, setFile] = useState<File | null>(null);
  /** Desktop: the picked video is referenced by path, never read into the webview. */
  const [localPath, setLocalPath] = useState<string | null>(null);
  const [urlInput, setUrlInput] = useState("");
  // `null` until the config arrives; `false` greys out options this machine cannot run.
  const [faceTrackingAvailable, setFaceTrackingAvailable] = useState<boolean | null>(null);
  const [subtitlesSupported, setSubtitlesSupported] = useState(true);
  // Desktop: installed agent that picks the clips ("" = the default from Settings).
  const [agentScan, setAgentScan] = useState<AgentScan | null>(null);
  const [agentChoice, setAgentChoice] = useState("");
  // Desktop: languages for this project, starting from the Settings defaults.
  const [languages, setLanguages] = useState<LanguageChoices | null>(null);
  const [spokenLanguage, setSpokenLanguage] = useState("auto");
  /** "" = subtitles in the spoken language. */
  const [subtitleLanguage, setSubtitleLanguage] = useState("");
  const [dragging, setDragging] = useState(false);
  const [showAdvanced, setShowAdvanced] = useState(false);
  const [viralityThreshold, setViralityThreshold] = useState(80);
  const [showCustomAr, setShowCustomAr] = useState(false);
  const [bRoll, setBRoll] = useState(true);
  const [silenceTrim, setSilenceTrim] = useState(true);
  const [ratio, setRatio] = useState<(typeof RATIOS)[number]["id"]>("9:16");
  const [customWidthPx, setCustomWidthPx] = useState(1080);
  const [customHeightPx, setCustomHeightPx] = useState(1920);
  const [durationRange, setDurationRange] = useState<[number, number]>([20, 60]);
  const durationIndices: [number, number] = [
    getDurationIndex(durationRange[0]),
    getDurationIndex(durationRange[1]),
  ];
  const viralityIndex = getViralityIndex(viralityThreshold);
  const [layoutMode, setLayoutMode] = useState<"face" | "crop">("face");
  const [strategy, setStrategy] = useState<(typeof STRATEGIES)[number]["id"]>("viral");
  const [processState, setProcessState] = useState<ProcessState>("idle");
  const [sourceError, setSourceError] = useState<string | null>(null);
  const [cooldownDuration, setCooldownDuration] = useState(DEFAULT_JOB_COOLDOWN_SECONDS);
  const [cooldownLeft, setCooldownLeft] = useState<number>(() => getStoredCooldownRemaining());
  const [targetClips, setTargetClips] = useState(5);
  const [instructions, setInstructions] = useState("");
  const [captionStyle, setCaptionStyle] = useState<CaptionStyleId>("hormozi");
  const captionStyles = [
    {
      value: "hormozi" as const,
      ...t.upload.captionStyles.hormozi,
    },
    {
      value: "clean" as const,
      ...t.upload.captionStyles.clean,
    },
    {
      value: "cyber" as const,
      ...t.upload.captionStyles.cyber,
    },
    {
      value: "karaoke" as const,
      ...t.upload.captionStyles.karaoke,
    },
  ];
  const captionSummary =
    captionStyles.find((c) => c.value === captionStyle)?.summary ?? captionStyles[0].summary;
  const ratioLabel = t.upload.ratios[ratio]?.label ?? ratio;
  const [activeAi, setActiveAi] = useState<{ provider: string; model: string }>(() => {
    return loadSelectedAiConfig() ?? { provider: "gemini", model: "gemini-3.8-flash" };
  });

  // Source + instructions handed over from the gallery's quick-create box.
  useEffect(() => {
    const pending = takePendingSource();
    if (!pending) return;
    if (pending.file) {
      setFile(pending.file);
      setSource("file");
    } else if (pending.path) {
      setLocalPath(pending.path);
      setSource("file");
    } else if (pending.url) {
      setUrlInput(pending.url);
      setSource("url");
    }
    if (pending.instructions) setInstructions(pending.instructions.slice(0, MAX_INSTRUCTIONS));
  }, []);

  // Desktop: OS drag-and-drop arrives as a window event with file paths.
  useEffect(() => {
    if (!desktop) return;
    let unsubscribe: (() => void) | undefined;
    let disposed = false;
    onDesktopFileDrop({
      onHover: setDragging,
      onDrop: (paths) => {
        const picked = paths.find(isVideoPath) ?? paths[0];
        if (!picked) return;
        setSource("file");
        if (isVideoPath(picked)) {
          setLocalPath(picked);
          setSourceError(null);
        } else {
          setSourceError(
            t.upload.toastUnsupportedExt.replace("{ext}", picked.split(".").pop() || "?"),
          );
        }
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
  }, [desktop, t]);

  useEffect(() => {
    if (!desktop) return;
    let mounted = true;
    Promise.all([desktopApi.listAgents(false), desktopApi.getSettings()])
      .then(([scan, settings]) => {
        if (!mounted) return;
        setAgentScan(scan);
        setAgentChoice(settings.default_agent ?? "");
      })
      .catch(() => {});
    return () => {
      mounted = false;
    };
  }, [desktop]);

  const chooseLocalFile = async () => {
    if (!desktop) {
      fileInput.current?.click();
      return;
    }
    const picked = await pickVideoPath(t.upload.browseFiles).catch(() => null);
    if (picked) {
      setLocalPath(picked);
      setSourceError(null);
    }
  };

  useEffect(() => {
    let mounted = true;
    apiConfig
      .get()
      .then((cfg) => {
        if (!mounted) return;
        if (cfg.face_tracking === false) {
          setFaceTrackingAvailable(false);
          setLayoutMode("crop");
        } else {
          setFaceTrackingAvailable(true);
        }
        setSubtitlesSupported(cfg.subtitles_supported !== false);
        if (desktop && cfg.whisper_languages?.length) {
          setLanguages({
            spoken: cfg.whisper_languages,
            subtitle: cfg.subtitle_languages ?? [],
            labels: cfg.whisper_language_labels ?? {},
          });
          setSpokenLanguage(cfg.whisper_language || "auto");
          setSubtitleLanguage(cfg.subtitle_language ?? "");
        }
        const prov = cfg.provider || "gemini";
        const model = cfg.model || cfg.providers?.[prov]?.model || "gemini-3.8-flash";
        setActiveAi({ provider: prov, model });
        saveSelectedAiConfig(prov, model);
        if (typeof cfg.limits?.cooldown_seconds === "number") {
          setCooldownDuration(Math.max(0, cfg.limits.cooldown_seconds));
        }
      })
      .catch(() => {});
    return () => {
      mounted = false;
    };
  }, [desktop]);

  useEffect(() => {
    if (cooldownLeft <= 0) return;
    const timer = setInterval(() => {
      const next = getStoredCooldownRemaining();
      setCooldownLeft(next);
    }, 500);
    return () => clearInterval(timer);
  }, [cooldownLeft]);

  const startProcessing = async () => {
    if (processState !== "idle") return;
    if (cooldownLeft > 0) {
      toast.warning(t.upload.toastCooldownWait.replace("{seconds}", String(cooldownLeft)));
      return;
    }

    setSourceError(null);
    if (source === "file") {
      const pickedName = desktop ? localPath : file?.name;
      if (!pickedName) {
        setSourceError(t.upload.toastSelectFile);
        toast.error(t.upload.toastSelectFile);
        void chooseLocalFile();
        return;
      }
      const ext = pickedName.substring(pickedName.lastIndexOf(".")).toLowerCase();
      if (![".mp4", ".mov", ".m4v", ".mkv", ".webm"].includes(ext)) {
        const msg = t.upload.toastUnsupportedExt.replace("{ext}", ext || "?");
        setSourceError(msg);
        toast.error(msg);
        return;
      }
    } else {
      const trimmedUrl = urlInput.trim();
      if (!trimmedUrl) {
        setSourceError(t.upload.toastEnterUrl);
        toast.error(t.upload.toastEnterUrl);
        return;
      }
      try {
        const parsed = new URL(trimmedUrl);
        if (parsed.protocol !== "http:" && parsed.protocol !== "https:") {
          throw new Error("invalid protocol");
        }
      } catch {
        setSourceError(t.upload.toastInvalidUrl);
        toast.error(t.upload.toastInvalidUrl);
        return;
      }
    }

    // Browse-first: signed-out users sign in, then this submission continues.
    if (!requireAuth(() => void startProcessingRef.current())) return;

    setProcessState("running");
    try {
      const finalAspect = showCustomAr ? getClosestAspect(customWidthPx, customHeightPx) : ratio;

      const options = {
        num_clips: targetClips,
        min_len: durationRange[0],
        max_len: durationRange[1],
        aspect: finalAspect,
        layout: layoutMode === "face" && faceTrackingAvailable === false ? "crop" : layoutMode,
        subtitles: subtitlesSupported,
        remove_silence: silenceTrim,
        show_title: true,
        instructions: instructions.trim(),
        virality_threshold: viralityThreshold,
        custom_dimensions: showCustomAr
          ? { width: customWidthPx, height: customHeightPx }
          : undefined,
        ...(desktop && agentChoice ? { agent: agentChoice } : {}),
        // Until the config arrives the core uses the Settings defaults.
        ...(desktop && languages
          ? { language: spokenLanguage, subtitle_language: subtitleLanguage }
          : {}),
      };
      const job = await createJob({
        file: source === "file" && !desktop ? file : null,
        path: source === "file" && desktop ? localPath : null,
        url: source === "url" ? urlInput.trim() : null,
        options,
        ...(desktop ? {} : { headers: buildSelectedAiHeaders(activeAi) }),
      });
      saveLastPreset({
        num_clips: options.num_clips,
        min_len: options.min_len,
        max_len: options.max_len,
        aspect: options.aspect,
        layout: options.layout,
        subtitles: options.subtitles,
        remove_silence: options.remove_silence,
        show_title: options.show_title,
      });
      setActiveJobId(job.id);
      if (cooldownDuration > 0) {
        storeCooldownSeconds(cooldownDuration);
        setCooldownLeft(cooldownDuration);
      }
      setProcessState("done");
      toast.success(t.upload.toastUploadSuccess, {
        description: t.upload.toastUploadDesc.replace("{id}", job.id.slice(-6)),
      });
      setTimeout(() => {
        navigate({ to: "/app/clips/$id", params: { id: job.id } });
      }, 700);
    } catch (err: unknown) {
      setProcessState("idle");
      if (err instanceof ApiError && err.status === 429) {
        const wait = err.retryAfter ?? cooldownDuration;
        if (wait > 0) {
          storeCooldownSeconds(wait);
          setCooldownLeft(wait);
        }
      }
      const msg = err instanceof Error ? err.message : t.upload.toastUploadFailed;
      setSourceError(msg);
      toast.error(msg);
    }
  };

  const startProcessingRef = useRef(startProcessing);
  startProcessingRef.current = startProcessing;

  const pickedName = desktop
    ? localPath
      ? fileNameFromPath(localPath)
      : null
    : (file?.name ?? null);

  const onDrop = (e: DragEvent<HTMLDivElement>) => {
    e.preventDefault();
    if (desktop) return;
    setDragging(false);
    const dropped = e.dataTransfer.files?.[0];
    if (dropped) {
      setFile(dropped);
      setSourceError(null);
    }
  };

  const processLabel =
    processState === "running"
      ? t.upload.uploadingProcessing
      : processState === "done"
        ? t.upload.started
        : cooldownLeft > 0
          ? t.upload.cooldownButtonLabel.replace("{seconds}", String(cooldownLeft))
          : null;
  const processIcon =
    processState === "running"
      ? "progress_activity"
      : processState === "done"
        ? "check_circle"
        : cooldownLeft > 0
          ? "schedule"
          : "check_circle";

  return (
    <>
      <div className="flex flex-col w-full">
        <div className="relative w-full px-4 sm:px-space-lg pt-space-md pb-44 sm:pb-28 max-w-[1720px] mx-auto">
          <div
            className="absolute inset-0 overflow-hidden pointer-events-none -z-10"
            aria-hidden="true"
          >
            <div className="absolute top-12 left-1/4 w-96 h-96 bg-primary-fixed/30 rounded-full blur-3xl"></div>
            <div className="absolute top-48 right-10 w-80 h-80 bg-secondary-fixed/40 rounded-full blur-3xl"></div>
          </div>
          <div className="flex flex-col md:flex-row md:items-center justify-between gap-space-md pb-space-md sm:pb-space-lg">
            <div className="flex flex-col min-w-0">
              <div className="flex flex-wrap items-center gap-space-xs mb-1">
                <span className="inline-flex items-center gap-1 px-2.5 py-0.5 rounded-full bg-secondary-container text-on-secondary-container font-label-sm text-label-sm font-semibold tracking-wide uppercase">
                  <span className="w-1.5 h-1.5 rounded-full bg-primary animate-pulse"></span>{" "}
                  {t.upload.pipelineConfig}{" "}
                </span>
                <span className="text-outline-variant font-label-sm text-label-sm">•</span>
                <span className="text-on-surface-variant font-label-sm text-label-sm truncate max-w-[220px] sm:max-w-none">
                  {pickedName ?? t.upload.newProject}
                </span>
              </div>
              <h1 className="font-headline-sm sm:font-headline-lg text-headline-sm sm:text-headline-lg font-normal text-on-surface tracking-tight">
                {t.upload.pageTitle}
              </h1>
              <p className="font-body-md text-body-md text-on-surface-variant max-w-2xl mt-0.5">
                {t.upload.pageSubtitle}
              </p>
            </div>
          </div>{" "}
          <div className="grid grid-cols-1 lg:grid-cols-12 gap-space-lg items-start">
            <div className="lg:col-span-7 flex flex-col gap-space-lg">
              <div className="bg-surface-container-low rounded-xl p-space-md shadow-xs">
                <div className="flex flex-col sm:flex-row sm:flex-wrap sm:items-center justify-between gap-2 pb-space-sm mb-space-sm border-b-0">
                  <div className="grid grid-cols-2 sm:inline-flex w-full sm:w-auto items-center gap-1 bg-surface-container-high p-1 rounded-full shrink-0">
                    <button
                      className={`${source === "file" ? TAB_ON : TAB_OFF} justify-center`}
                      onClick={() => {
                        setSource("file");
                        setSourceError(null);
                      }}
                      id="tab-btn-file"
                      type="button"
                    >
                      <span className="material-symbols-outlined text-[16px]">upload_file</span>
                      <span>{t.upload.tabFile}</span>
                    </button>
                    <button
                      className={`${source === "url" ? TAB_ON : TAB_OFF} justify-center`}
                      onClick={() => {
                        setSource("url");
                        setSourceError(null);
                      }}
                      id="tab-btn-url"
                      type="button"
                    >
                      <span className="material-symbols-outlined text-[16px]">link</span>
                      <span>{t.upload.tabUrl}</span>
                    </button>
                  </div>
                  <div className="flex items-center gap-1.5 min-w-0">
                    <span className="font-label-sm text-label-sm text-outline">
                      {t.upload.supportedFormats}
                    </span>
                    <span
                      className="material-symbols-outlined text-outline text-[16px] shrink-0"
                      title={t.upload.hwAccelHint}
                    >
                      info
                    </span>
                  </div>
                </div>{" "}
                {source === "file" && (
                  <div
                    className={`relative group cursor-pointer rounded-xl px-4 py-8 sm:p-space-xl flex flex-col items-center justify-center text-center transition-all hover:bg-surface-container-high/60 ${dragging ? "bg-primary-fixed/40" : "bg-surface-container-lowest"}`}
                    id="dropzone-area"
                    role="button"
                    tabIndex={0}
                    onClick={() => void chooseLocalFile()}
                    onKeyDown={(e) => {
                      if (e.key === "Enter" || e.key === " ") void chooseLocalFile();
                    }}
                    onDragOver={(e) => {
                      if (desktop) return;
                      e.preventDefault();
                      setDragging(true);
                    }}
                    onDragLeave={() => !desktop && setDragging(false)}
                    onDrop={onDrop}
                    style={{
                      backgroundImage:
                        "radial-gradient(circle at center, rgba(103, 80, 164, 0.04) 0%, transparent 70%)",
                    }}
                  >
                    <svg
                      className="absolute inset-0 w-full h-full pointer-events-none rounded-xl"
                      xmlns="http://www.w3.org/2000/svg"
                    >
                      <rect
                        className="transition-colors group-hover:stroke-primary"
                        fill="none"
                        height="calc(100% - 4px)"
                        rx="12"
                        stroke="#cbc4d2"
                        strokeDasharray="8 8"
                        strokeWidth="2"
                        width="calc(100% - 4px)"
                        x="2"
                        y="2"
                      ></rect>
                    </svg>
                    <input
                      ref={fileInput}
                      disabled={desktop}
                      type="file"
                      accept="video/mp4,video/quicktime,video/x-matroska,video/webm,.mov,.mkv,.mp4,.webm"
                      className="sr-only"
                      onChange={(e) => {
                        setFile(e.target.files?.[0] ?? null);
                        setSourceError(null);
                      }}
                    />
                    <div className="relative z-10 flex flex-col items-center">
                      <div className="w-16 h-16 rounded-full bg-primary-fixed flex items-center justify-center text-on-primary-fixed mb-space-sm group-hover:scale-110 transition-transform shadow-xs">
                        <span className="material-symbols-outlined text-[32px]">
                          {pickedName ? "movie" : "cloud_upload"}
                        </span>
                      </div>
                      <h3 className="font-title-md text-title-md font-medium text-on-surface break-all">
                        {pickedName ?? t.upload.dropPrompt}
                      </h3>
                      {pickedName && (
                        <p className="font-label-md text-label-md text-primary mt-1">
                          {file && !desktop ? `${formatSize(file.size)} • ` : ""}
                          {t.upload.readyToIngest}
                        </p>
                      )}
                      <p className="font-body-md text-body-md text-on-surface-variant mt-1 max-w-sm">
                        {" "}
                        {t.common.or}{" "}
                        <span className="text-primary font-medium underline underline-offset-4 decoration-primary/40 group-hover:decoration-primary">
                          {t.upload.browseFiles}
                        </span>{" "}
                        {t.upload.fromWorkstation}{" "}
                      </p>
                      <div className="flex flex-wrap items-center justify-center gap-2 mt-space-md">
                        <span className="inline-flex items-center gap-1 px-2.5 py-1 rounded-full bg-surface-container font-label-sm text-label-sm text-on-surface-variant">
                          <span className="material-symbols-outlined text-[14px] text-primary">
                            speed
                          </span>{" "}
                          {t.upload.upTo4k}{" "}
                        </span>
                        <span className="inline-flex items-center gap-1 px-2.5 py-1 rounded-full bg-surface-container font-label-sm text-label-sm text-on-surface-variant">
                          <span className="material-symbols-outlined text-[14px] text-primary">
                            data_object
                          </span>{" "}
                          {t.upload.max500mb}{" "}
                        </span>
                        <span className="inline-flex items-center gap-1 px-2.5 py-1 rounded-full bg-surface-container font-label-sm text-label-sm text-on-surface-variant">
                          <span className="material-symbols-outlined text-[14px] text-primary">
                            subtitles
                          </span>{" "}
                          {t.upload.multiAudio}{" "}
                        </span>
                      </div>
                    </div>
                  </div>
                )}
                {source === "url" && (
                  <div
                    className="mt-space-xs p-space-md rounded-xl bg-surface-container-lowest"
                    id="url-input-area"
                  >
                    <label className="font-label-md text-label-md font-medium text-on-surface mb-2 block">
                      {t.upload.directLinkLabel}
                    </label>{" "}
                    <div className="flex flex-col sm:flex-row items-stretch sm:items-center gap-space-xs">
                      <div className="relative flex-1 min-w-0 flex items-center bg-surface-container rounded-lg px-3 py-2">
                        <span className="material-symbols-outlined text-outline mr-2 text-[20px] shrink-0">
                          link
                        </span>
                        <input
                          className="w-full min-w-0 bg-transparent text-on-surface font-body-md text-body-md focus:outline-hidden placeholder:text-outline"
                          placeholder={t.upload.urlPlaceholder}
                          type="url"
                          value={urlInput}
                          onChange={(e) => {
                            setUrlInput(e.target.value);
                            if (sourceError) setSourceError(null);
                          }}
                        />
                      </div>
                      <button
                        className="px-5 h-11 rounded-lg bg-secondary text-on-secondary font-label-md text-label-md hover:bg-secondary/90 transition-colors flex items-center justify-center gap-1 shrink-0 cursor-pointer disabled:opacity-60 disabled:cursor-default"
                        type="button"
                        disabled={processState !== "idle" || cooldownLeft > 0}
                        onClick={startProcessing}
                      >
                        <span className="material-symbols-outlined text-[18px]">
                          {cooldownLeft > 0 ? "schedule" : "download"}
                        </span>
                        <span>
                          {cooldownLeft > 0
                            ? t.upload.cooldownButtonLabel.replace(
                                "{seconds}",
                                String(cooldownLeft),
                              )
                            : t.upload.importUrl}
                        </span>
                      </button>
                    </div>{" "}
                    <div className="flex flex-wrap items-center gap-x-4 gap-y-1.5 mt-2 text-on-surface-variant font-label-sm text-label-sm">
                      <span className="flex items-center gap-1">
                        <span className="w-2 h-2 rounded-full bg-primary"></span> YouTube VOD
                      </span>
                      <span className="flex items-center gap-1">
                        <span className="w-2 h-2 rounded-full bg-primary"></span> TikTok &amp; Reels
                      </span>
                      <span className="flex items-center gap-1">
                        <span className="w-2 h-2 rounded-full bg-primary"></span>{" "}
                        {t.upload.gdrivePublic}
                      </span>
                    </div>
                  </div>
                )}
                {sourceError && (
                  <div
                    role="alert"
                    className="mt-space-sm p-3 rounded-xl bg-error-container text-on-error-container text-xs flex items-center gap-2"
                  >
                    <span className="material-symbols-outlined text-[18px] shrink-0 text-red-500">
                      error
                    </span>
                    <span>{sourceError}</span>
                  </div>
                )}
              </div>
              <div className="bg-surface-container-low rounded-xl p-space-md shadow-xs flex flex-col gap-space-md">
                <div className="flex items-center justify-between flex-wrap gap-2">
                  <div className="flex items-center gap-2">
                    <span className="w-7 h-7 rounded-full bg-primary-fixed text-on-primary-fixed flex items-center justify-center font-label-sm text-label-sm font-bold">
                      2
                    </span>
                    <h3 className="font-title-md text-title-md font-medium text-on-surface">
                      {t.upload.step2Title}
                    </h3>
                  </div>
                  <div className="flex items-center gap-2">
                    <button
                      className="flex items-center gap-1.5 px-3 py-1 rounded-full bg-surface-container-high hover:bg-surface-variant text-on-surface font-label-sm text-label-sm transition-colors cursor-pointer"
                      type="button"
                      aria-expanded={showAdvanced}
                      onClick={() => setShowAdvanced((v) => !v)}
                    >
                      <span
                        className="material-symbols-outlined text-[16px] text-primary"
                        id="toggle-adv-icon"
                      >
                        {showAdvanced ? "expand_less" : "tune"}
                      </span>
                      <span className="font-medium" id="toggle-adv-text">
                        {showAdvanced ? t.upload.hideAdvanced : t.upload.showAdvanced}
                      </span>
                    </button>
                    <span className="material-symbols-outlined text-outline text-[20px]">
                      settings_suggest
                    </span>
                  </div>
                </div>
                <div className="flex flex-col gap-2 bg-surface-container rounded-xl p-3">
                  <div className="flex flex-wrap items-center justify-between gap-1.5 font-label-md text-label-md">
                    <span className="text-on-surface font-medium">{t.upload.targetDuration}</span>
                    <span className="text-primary font-bold">
                      {durationRange[0]}s - {durationRange[1]}s{" "}
                      <span className="text-on-surface-variant font-normal text-xs">
                        (
                        {durationRange[1] <= 30
                          ? t.upload.optimalShorts
                          : durationRange[1] <= 60
                            ? t.upload.optimalReels
                            : t.upload.extendedClip}
                        )
                      </span>
                    </span>
                  </div>
                  <div className="py-2 px-1">
                    <Slider
                      value={durationIndices}
                      onValueChange={(val) => {
                        if (Array.isArray(val) && val.length === 2) {
                          const minSec = DURATION_STEPS[val[0]] ?? 10;
                          const maxSec = DURATION_STEPS[val[1]] ?? 60;
                          setDurationRange([minSec, maxSec]);
                        }
                      }}
                      min={0}
                      max={DURATION_STEPS.length - 1}
                      step={1}
                      minStepsBetweenThumbs={1}
                      aria-label={t.upload.targetDuration}
                      className="w-full cursor-pointer"
                    />
                  </div>
                  <div className="relative w-full h-5 font-label-sm text-[11px] text-outline px-1">
                    <span className="absolute left-1">
                      10s <span className="hidden sm:inline">(Min)</span>
                    </span>
                    <span
                      className="absolute -translate-x-1/2 text-center whitespace-nowrap"
                      style={{ left: "25%" }}
                    >
                      30s <span className="hidden sm:inline">(Shorts)</span>
                    </span>
                    <span
                      className="absolute -translate-x-1/2 text-center whitespace-nowrap"
                      style={{ left: "62.5%" }}
                    >
                      60s <span className="hidden sm:inline">(Reels)</span>
                    </span>
                    <span className="absolute right-1">
                      120s <span className="hidden sm:inline">({t.upload.durationMax})</span>
                    </span>
                  </div>
                </div>

                <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-2.5 bg-surface-container rounded-xl px-3 py-2.5">
                  <div className="flex flex-col min-w-0">
                    <span className="font-label-md text-label-md text-on-surface font-medium">
                      {t.upload.targetClips}
                    </span>
                    <span className="font-body-sm text-xs text-on-surface-variant">
                      {t.upload.targetClipsDesc}
                    </span>
                  </div>
                  <div className="flex items-center self-start sm:self-auto gap-1 bg-surface-container-lowest rounded-full p-1 shadow-xs shrink-0">
                    <button
                      type="button"
                      aria-label={t.upload.decrease5}
                      title={t.upload.decrease5}
                      disabled={targetClips <= MIN_CLIPS}
                      onClick={() => setTargetClips((n) => clampClips(n - 5))}
                      className="h-7 px-2 rounded-full flex items-center justify-center text-xs font-semibold text-on-surface-variant hover:bg-surface-container-high hover:text-on-surface disabled:opacity-30 transition-colors cursor-pointer"
                    >
                      -5
                    </button>
                    <button
                      type="button"
                      aria-label={t.upload.decrease1}
                      title={t.upload.decrease1}
                      disabled={targetClips <= MIN_CLIPS}
                      onClick={() => setTargetClips((n) => clampClips(n - 1))}
                      className="w-7 h-7 rounded-full flex items-center justify-center text-on-surface-variant hover:bg-surface-container-high hover:text-on-surface disabled:opacity-30 transition-colors cursor-pointer"
                    >
                      <span className="material-symbols-outlined text-[16px]">remove</span>
                    </button>
                    <input
                      aria-label="Target clips"
                      type="number"
                      min={MIN_CLIPS}
                      max={MAX_CLIPS}
                      value={targetClips}
                      onChange={(e) => setTargetClips(clampClips(Number(e.target.value)))}
                      className="w-9 bg-transparent text-center text-primary font-label-md text-sm font-bold focus:outline-hidden [appearance:textfield] [&::-webkit-inner-spin-button]:appearance-none [&::-webkit-outer-spin-button]:appearance-none"
                    />
                    <button
                      type="button"
                      aria-label={t.upload.increase1}
                      title={t.upload.increase1}
                      disabled={targetClips >= MAX_CLIPS}
                      onClick={() => setTargetClips((n) => clampClips(n + 1))}
                      className="w-7 h-7 rounded-full flex items-center justify-center text-on-surface-variant hover:bg-surface-container-high hover:text-on-surface disabled:opacity-30 transition-colors cursor-pointer"
                    >
                      <span className="material-symbols-outlined text-[16px]">add</span>
                    </button>
                    <button
                      type="button"
                      aria-label={t.upload.increase5}
                      title={t.upload.increase5}
                      disabled={targetClips >= MAX_CLIPS}
                      onClick={() => setTargetClips((n) => clampClips(n + 5))}
                      className="h-7 px-2 rounded-full flex items-center justify-center text-xs font-semibold text-on-surface-variant hover:bg-surface-container-high hover:text-on-surface disabled:opacity-30 transition-colors cursor-pointer"
                    >
                      +5
                    </button>
                  </div>
                </div>
                {showAdvanced && (
                  <div
                    className="flex flex-col gap-space-md transition-all duration-300"
                    id="heuristics-advanced-panel"
                  >
                    <div className="flex flex-col gap-2">
                      <label className="font-label-sm text-label-sm font-medium text-on-surface-variant">
                        {t.upload.speakerTracking}
                      </label>
                      <div className="grid grid-cols-1 gap-2">
                        <label
                          data-testid="layout-face-option"
                          aria-disabled={faceTrackingAvailable === false}
                          className={`flex items-center justify-between p-3 rounded-lg transition-colors ${
                            faceTrackingAvailable === false
                              ? "bg-surface-container opacity-60 cursor-not-allowed"
                              : layoutMode === "face"
                                ? "bg-surface-container-high ring-1 ring-primary cursor-pointer"
                                : "bg-surface-container hover:bg-surface-container-high cursor-pointer"
                          }`}
                          onClick={() => faceTrackingAvailable !== false && setLayoutMode("face")}
                        >
                          <div className="flex items-center gap-3">
                            <input
                              checked={layoutMode === "face"}
                              onChange={() => setLayoutMode("face")}
                              disabled={faceTrackingAvailable === false}
                              className="accent-primary w-4 h-4 cursor-pointer disabled:cursor-not-allowed"
                              name="speaker-tracking"
                              type="radio"
                            />
                            <div className="flex flex-col">
                              <span className="flex flex-wrap items-center gap-1.5 font-label-md text-label-md font-semibold text-on-surface">
                                {t.upload.smartFaceTracking}
                                {faceTrackingAvailable === false && (
                                  <span className="rounded-full bg-surface-container-highest px-2 py-0.5 text-[11px] font-medium text-on-surface-variant">
                                    {t.upload.faceNotInstalled}
                                  </span>
                                )}
                              </span>
                              <span className="font-body-sm text-body-sm text-on-surface-variant">
                                {faceTrackingAvailable === false
                                  ? t.upload.faceNotInstalledDesc
                                  : t.upload.smartFaceDesc}
                              </span>
                              {faceTrackingAvailable === false && (
                                <Link
                                  to="/app/settings"
                                  className="mt-1 w-fit text-label-sm font-medium text-primary underline underline-offset-2"
                                  onClick={(e) => e.stopPropagation()}
                                >
                                  {t.upload.openDoctor}
                                </Link>
                              )}
                            </div>
                          </div>
                          <span
                            className={`material-symbols-outlined text-[20px] ${faceTrackingAvailable === false ? "text-outline" : "text-primary"}`}
                          >
                            person_pin_circle
                          </span>
                        </label>
                        <label
                          className={`flex items-center justify-between p-3 rounded-lg cursor-pointer transition-colors ${layoutMode === "crop" ? "bg-surface-container-high ring-1 ring-primary" : "bg-surface-container hover:bg-surface-container-high"}`}
                          onClick={() => setLayoutMode("crop")}
                        >
                          <div className="flex items-center gap-3">
                            <input
                              checked={layoutMode === "crop"}
                              onChange={() => setLayoutMode("crop")}
                              className="accent-primary w-4 h-4 cursor-pointer"
                              name="speaker-tracking"
                              type="radio"
                            />
                            <div className="flex flex-col">
                              <span className="font-label-md text-label-md font-medium text-on-surface">
                                {t.upload.centerCrop}
                              </span>
                              <span className="font-body-sm text-body-sm text-on-surface-variant">
                                {t.upload.centerCropDesc}
                              </span>
                            </div>
                          </div>
                          <span className="material-symbols-outlined text-outline text-[20px]">
                            crop_free
                          </span>
                        </label>
                      </div>
                    </div>
                    <div className="flex flex-col gap-3 pt-2">
                      <div className="flex items-center justify-between gap-3">
                        <div className="flex flex-col min-w-0 flex-1">
                          <span className="font-label-md text-label-md font-semibold text-on-surface">
                            {t.upload.bRoll}
                          </span>
                          <span className="font-body-sm text-body-sm text-on-surface-variant">
                            {t.upload.bRollDesc}
                          </span>
                        </div>
                        <Toggle checked={bRoll} onChange={setBRoll} label={t.upload.bRoll} />
                      </div>
                      <div className="flex items-center justify-between gap-3">
                        <div className="flex flex-col min-w-0 flex-1">
                          <span className="font-label-md text-label-md font-semibold text-on-surface">
                            {t.upload.removeSilence}
                          </span>
                          <span className="font-body-sm text-body-sm text-on-surface-variant">
                            {t.upload.removeSilenceDesc}
                          </span>
                        </div>
                        <Toggle
                          checked={silenceTrim}
                          onChange={setSilenceTrim}
                          label={t.upload.removeSilence}
                        />
                      </div>
                      <div className="flex flex-col gap-2 pt-2">
                        <div className="flex flex-wrap items-center justify-between gap-1.5 font-label-md text-label-md">
                          <span className="text-on-surface font-semibold">
                            {t.upload.viralityThreshold}
                          </span>
                          <span className="text-primary font-bold">
                            {t.upload.viralityMinimum.replace("{pct}", String(viralityThreshold))}
                          </span>
                        </div>
                        <Slider
                          min={0}
                          max={VIRALITY_STEPS.length - 1}
                          step={1}
                          value={[viralityIndex]}
                          onValueChange={([idx]) => {
                            const val = VIRALITY_STEPS[idx] ?? 80;
                            setViralityThreshold(val);
                          }}
                          aria-label={t.upload.viralityThreshold}
                          className="w-full cursor-pointer py-1"
                        />
                        <div className="relative w-full h-5 text-xs text-on-surface-variant font-medium px-1">
                          <span className="absolute left-1">
                            50% <span className="hidden sm:inline">({t.upload.viralityLoose})</span>
                          </span>
                          <span className="absolute left-1/2 -translate-x-1/2 text-center whitespace-nowrap">
                            80%{" "}
                            <span className="hidden sm:inline">
                              ({t.upload.viralityRecommended})
                            </span>
                          </span>
                          <span className="absolute right-1">
                            95%{" "}
                            <span className="hidden sm:inline">({t.upload.viralityStrict})</span>
                          </span>
                        </div>
                        <p className="font-body-sm text-body-sm text-on-surface-variant">
                          {t.upload.viralityDesc.replace("{pct}", String(100 - viralityThreshold))}
                        </p>
                      </div>
                    </div>
                  </div>
                )}
              </div>
            </div>
            <div className="lg:col-span-5 flex flex-col gap-space-lg">
              <div className="bg-surface-container-low rounded-xl p-space-md shadow-xs flex flex-col gap-space-md">
                <div className="flex items-center justify-between">
                  <div className="flex items-center gap-2">
                    <span className="w-7 h-7 rounded-full bg-primary-fixed text-on-primary-fixed flex items-center justify-center font-label-sm text-label-sm font-bold">
                      1
                    </span>
                    <h3 className="font-title-md text-title-md font-medium text-on-surface">
                      {t.upload.targetPlatform}
                    </h3>
                  </div>
                  <span className="text-primary font-label-sm text-label-sm font-semibold uppercase">
                    {t.upload.smartReframe}
                  </span>
                </div>
                <div className="grid grid-cols-2 gap-space-xs" role="radiogroup">
                  {RATIOS.map((r) => {
                    const active = ratio === r.id;
                    return (
                      <label
                        key={r.id}
                        className={
                          active
                            ? "relative flex flex-col p-3 rounded-xl bg-secondary-container text-on-secondary-container cursor-pointer shadow-xs transition-all"
                            : "relative flex flex-col p-3 rounded-xl bg-surface-container hover:bg-surface-container-high text-on-surface cursor-pointer transition-all"
                        }
                      >
                        <input
                          checked={active}
                          onChange={() => setRatio(r.id)}
                          className="sr-only"
                          name="aspect-ratio"
                          type="radio"
                        />
                        <div className="flex items-center justify-between mb-2">
                          <div
                            className={`${r.box} rounded-sm flex items-center justify-center ${active ? "bg-primary text-on-primary" : "bg-surface-container-highest text-on-surface-variant"}`}
                          >
                            <span className={`text-[10px] ${active ? "font-bold" : "font-medium"}`}>
                              {r.id}
                            </span>
                          </div>
                          {active ? (
                            <span
                              className="material-symbols-outlined text-[20px] text-primary"
                              style={{ fontVariationSettings: "'FILL' 1" }}
                            >
                              check_circle
                            </span>
                          ) : (
                            <span className="w-4 h-4 rounded-full bg-surface-container-highest"></span>
                          )}
                        </div>
                        <span
                          className={`font-title-sm text-title-sm ${active ? "font-bold" : "font-medium"}`}
                        >
                          {t.upload.ratios[r.id].title}
                        </span>
                        <span
                          className={`font-body-sm text-body-sm mt-0.5 ${active ? "text-on-secondary-container" : "text-on-surface-variant"}`}
                        >
                          {t.upload.ratios[r.id].size}
                        </span>
                        {active ? (
                          <span className="mt-2 inline-flex items-center gap-1 font-label-sm text-[10px] uppercase tracking-wider text-primary font-bold">
                            <span className="w-1.5 h-1.5 rounded-full bg-primary"></span>{" "}
                            {t.upload.autoFaceLock}
                          </span>
                        ) : (
                          <span className="mt-2 text-on-surface-variant font-label-sm text-[10px]">
                            {t.upload.ratios[r.id].note}
                          </span>
                        )}
                      </label>
                    );
                  })}
                </div>
                <div className="pt-2">
                  <button
                    className="flex items-center justify-between w-full text-on-surface-variant hover:text-on-surface font-label-md text-label-md py-1 cursor-pointer"
                    id="toggle-custom-ar"
                    type="button"
                    aria-expanded={showCustomAr}
                    onClick={() => setShowCustomAr((v) => !v)}
                  >
                    <span className="flex items-center gap-1.5 font-medium">
                      <span className="material-symbols-outlined text-[16px]">tune</span>
                      {t.upload.customCropOverride}
                    </span>
                    <span
                      className={`material-symbols-outlined text-[18px] transition-transform ${showCustomAr ? "rotate-180" : ""}`}
                    >
                      keyboard_arrow_down
                    </span>
                  </button>{" "}
                  <div
                    className={`${showCustomAr ? "flex flex-col gap-3" : "hidden"} mt-2 p-3 bg-surface-container rounded-lg`}
                    id="custom-ar-panel"
                  >
                    <div className="grid grid-cols-2 gap-3">
                      <div>
                        <label className="font-label-sm text-label-sm text-on-surface-variant block mb-1">
                          {t.upload.widthPx}
                        </label>
                        <div className="relative flex items-center">
                          <input
                            className="w-full bg-surface-container-lowest text-on-surface font-label-md text-label-md px-3 py-1.5 pr-8 rounded-lg focus:outline-hidden focus:ring-1 focus:ring-primary"
                            type="number"
                            min={240}
                            max={3840}
                            step={10}
                            value={customWidthPx}
                            onChange={(e) => setCustomWidthPx(Math.max(1, Number(e.target.value)))}
                          />
                          <span className="absolute right-2.5 font-label-sm text-[11px] text-outline pointer-events-none font-medium">
                            px
                          </span>
                        </div>
                      </div>
                      <div>
                        <label className="font-label-sm text-label-sm text-on-surface-variant block mb-1">
                          {t.upload.heightPx}
                        </label>
                        <div className="relative flex items-center">
                          <input
                            className="w-full bg-surface-container-lowest text-on-surface font-label-md text-label-md px-3 py-1.5 pr-8 rounded-lg focus:outline-hidden focus:ring-1 focus:ring-primary"
                            type="number"
                            min={240}
                            max={3840}
                            step={10}
                            value={customHeightPx}
                            onChange={(e) => setCustomHeightPx(Math.max(1, Number(e.target.value)))}
                          />
                          <span className="absolute right-2.5 font-label-sm text-[11px] text-outline pointer-events-none font-medium">
                            px
                          </span>
                        </div>
                      </div>
                    </div>

                    <div className="flex flex-wrap items-center justify-between gap-2 pt-1 border-t border-outline-variant/30 text-xs">
                      <div className="flex items-center gap-1.5 text-on-surface-variant">
                        <span className="material-symbols-outlined text-[15px] text-primary">
                          aspect_ratio
                        </span>
                        <span>
                          {t.upload.computedRatio}:{" "}
                          <strong className="text-on-surface font-semibold">
                            {getAspectRatioLabel(customWidthPx, customHeightPx)}
                          </strong>{" "}
                          ({customWidthPx} × {customHeightPx} px)
                        </span>
                      </div>
                      <div className="flex items-center gap-1 flex-wrap">
                        {[
                          { label: "1080×1920 (9:16)", w: 1080, h: 1920, r: "9:16" },
                          { label: "1080×1080 (1:1)", w: 1080, h: 1080, r: "1:1" },
                          { label: "1080×1350 (4:5)", w: 1080, h: 1350, r: "4:5" },
                          { label: "1920×1080 (16:9)", w: 1920, h: 1080, r: "16:9" },
                        ].map((p) => (
                          <button
                            key={p.label}
                            type="button"
                            onClick={() => {
                              setCustomWidthPx(p.w);
                              setCustomHeightPx(p.h);
                              setRatio(p.r as (typeof RATIOS)[number]["id"]);
                            }}
                            className={`px-2 py-0.5 rounded text-[11px] font-medium transition-colors cursor-pointer ${
                              customWidthPx === p.w && customHeightPx === p.h
                                ? "bg-primary text-on-primary"
                                : "bg-surface-container-lowest text-on-surface-variant hover:bg-surface-container-high"
                            }`}
                          >
                            {p.label}
                          </button>
                        ))}
                      </div>
                    </div>
                  </div>
                </div>
              </div>
              <div className="bg-surface-container-low rounded-xl p-space-md shadow-xs flex flex-col gap-space-md">
                <div className="flex items-center justify-between">
                  <div className="flex items-center gap-2">
                    <span className="w-7 h-7 rounded-full bg-primary-fixed text-on-primary-fixed flex items-center justify-center font-label-sm text-label-sm font-bold">
                      3
                    </span>
                    <h3 className="font-title-md text-title-md font-medium text-on-surface">
                      {t.upload.clipObjectiveTitle}
                    </h3>
                  </div>
                  <span className="font-label-sm text-label-sm text-outline">
                    {t.upload.pacingHeuristic}
                  </span>
                </div>
                <div className="flex flex-col gap-2">
                  <label className="font-label-sm text-label-sm font-medium text-on-surface-variant">
                    {t.upload.strategyTitle}
                  </label>
                  <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
                    {STRATEGIES.map((s) => {
                      const active = strategy === s.id;
                      return (
                        <button
                          key={s.id}
                          type="button"
                          aria-pressed={active}
                          onClick={() => setStrategy(s.id)}
                          className={
                            active
                              ? "p-3 rounded-xl bg-primary-fixed text-on-primary-fixed cursor-pointer flex items-start gap-2.5 shadow-xs text-left transition-all"
                              : "p-3 rounded-xl bg-surface-container hover:bg-surface-container-high text-on-surface cursor-pointer flex items-start gap-2.5 text-left transition-all"
                          }
                        >
                          <span
                            className={`material-symbols-outlined text-[20px] shrink-0 mt-0.5 ${active ? "text-primary" : "text-on-surface-variant"}`}
                            style={active ? { fontVariationSettings: "'FILL' 1" } : undefined}
                          >
                            {s.icon}
                          </span>
                          <div className="flex flex-col">
                            <span
                              className={`font-label-lg text-label-lg ${active ? "font-bold" : "font-medium"}`}
                            >
                              {t.upload.strategies[s.id].title}
                            </span>
                            <span
                              className={`font-body-sm text-body-sm leading-tight mt-0.5 ${active ? "text-on-primary-fixed-variant" : "text-on-surface-variant"}`}
                            >
                              {t.upload.strategies[s.id].desc}
                            </span>
                          </div>
                        </button>
                      );
                    })}
                  </div>
                </div>
                <div className="flex flex-col gap-1.5">
                  <label className="font-label-sm text-label-sm font-medium text-on-surface-variant">
                    {t.upload.captionStyleTitle}
                  </label>
                  <Dropdown
                    aria-label={t.upload.captionStyleTitle}
                    tone="container"
                    size="md"
                    className="p-2.5"
                    value={captionStyle}
                    onValueChange={setCaptionStyle}
                    options={captionStyles}
                    renderValue={(o) => (
                      <span className="flex items-center gap-2.5 min-w-0">
                        <span className="w-8 h-8 shrink-0 rounded-sm bg-primary text-on-primary flex items-center justify-center font-bold text-xs uppercase shadow-xs">
                          CC
                        </span>
                        <span className="flex flex-col min-w-0">
                          <span className="font-label-md text-label-md font-semibold text-on-surface truncate">
                            {o.label}
                          </span>
                          <span className="font-body-sm text-body-sm text-on-surface-variant truncate">
                            {o.description}
                          </span>
                        </span>
                      </span>
                    )}
                  />
                </div>
                {desktop && languages && (
                  <div className="flex flex-col gap-1.5">
                    <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
                      <div className="flex flex-col gap-1.5 min-w-0">
                        <label
                          htmlFor="studio-language"
                          className="font-label-sm text-label-sm font-medium text-on-surface-variant"
                        >
                          {t.desktop.whisperLanguage}
                        </label>
                        <Dropdown
                          id="studio-language"
                          tone="container"
                          size="md"
                          icon="record_voice_over"
                          value={spokenLanguage}
                          onValueChange={setSpokenLanguage}
                          options={languages.spoken.map((code) => ({
                            value: code,
                            label:
                              code === "auto"
                                ? t.desktop.languageAuto
                                : languageLabel(code, locale, languages.labels[code]),
                          }))}
                        />
                      </div>
                      <div className="flex flex-col gap-1.5 min-w-0">
                        <label
                          htmlFor="studio-subtitle-language"
                          className="font-label-sm text-label-sm font-medium text-on-surface-variant"
                        >
                          {t.desktop.subtitleLanguage}
                        </label>
                        <Dropdown
                          id="studio-subtitle-language"
                          tone="container"
                          size="md"
                          icon="subtitles"
                          disabled={!subtitlesSupported}
                          value={subtitleLanguage || SAME_LANGUAGE}
                          onValueChange={(v) => setSubtitleLanguage(v === SAME_LANGUAGE ? "" : v)}
                          options={[
                            { value: SAME_LANGUAGE, label: t.desktop.subtitleLanguageSame },
                            ...languages.subtitle.map((code) => ({
                              value: code,
                              label: languageLabel(code, locale, languages.labels[code]),
                            })),
                          ]}
                        />
                      </div>
                    </div>
                    {spokenLanguage === "auto" && (
                      <p className="font-body-sm text-body-sm text-on-surface-variant">
                        {t.desktop.languageAutoHint}
                      </p>
                    )}
                    {subtitleLanguage && subtitleLanguage !== spokenLanguage && (
                      <p className="font-body-sm text-body-sm text-on-surface-variant">
                        {t.desktop.subtitleLanguageHint}
                      </p>
                    )}
                  </div>
                )}
                <div className="flex flex-col gap-1.5">
                  <div className="flex items-center justify-between">
                    <label
                      htmlFor="clip-instructions"
                      className="font-label-sm text-label-sm font-medium text-on-surface-variant"
                    >
                      {t.upload.instructionsTitle}
                    </label>
                    <span className="font-label-sm text-label-sm text-outline">
                      {instructions.length}/{MAX_INSTRUCTIONS}
                    </span>
                  </div>
                  <textarea
                    id="clip-instructions"
                    rows={4}
                    maxLength={MAX_INSTRUCTIONS}
                    value={instructions}
                    onChange={(e) => setInstructions(e.target.value)}
                    placeholder={t.upload.instructionsPlaceholder}
                    className="w-full resize-y bg-surface-container rounded-lg px-3 py-2.5 text-on-surface font-body-md text-body-md focus:outline-hidden focus:ring-1 focus:ring-primary hover:bg-surface-container-high focus:bg-surface-container-lowest transition-colors"
                  />
                  <p className="font-body-sm text-body-sm text-on-surface-variant">
                    {t.upload.instructionsNote}
                  </p>
                </div>
              </div>
            </div>
          </div>
        </div>
        <div
          data-testid="upload-bottom-toolbar"
          className="fixed bottom-0 left-0 right-0 lg:left-(--studio-sidebar-width) z-30 bg-surface-container-low/95 backdrop-blur-xl border-t border-outline-variant/40 shadow-[0_-4px_20px_rgba(79,55,138,0.10)] pb-[env(safe-area-inset-bottom)]"
        >
          <div className="max-w-[1720px] mx-auto px-4 sm:px-space-lg py-2.5 sm:py-3 flex flex-col sm:flex-row items-stretch sm:items-center justify-between gap-2.5 sm:gap-space-md">
            <div className="flex items-center gap-3 min-w-0">
              <div className="hidden md:flex items-center justify-center w-11 h-11 shrink-0 rounded-full bg-secondary-container text-on-secondary-container">
                <span className="material-symbols-outlined text-[22px]">tune</span>
              </div>
              <div className="min-w-0">
                <h4 className="font-title-sm text-title-sm font-medium text-on-surface truncate">
                  {t.upload.summaryTitle}
                </h4>
                <p className="font-body-sm text-body-sm text-on-surface-variant truncate">
                  {t.upload.presetPrefix}: {ratioLabel} • {captionSummary} •{" "}
                  {layoutMode === "face" ? t.upload.facialTrackingOn : t.upload.centerCrop} •{" "}
                  {t.upload.durationLabel}: {durationRange[0]}s - {durationRange[1]}s •{" "}
                  {targetClips} {targetClips === 1 ? t.upload.clipSingular : t.upload.clipPlural}
                </p>
              </div>
            </div>
            <div className="flex items-center gap-space-sm shrink-0">
              {desktop ? (
                <div className="flex flex-col items-end gap-0.5">
                  <label
                    htmlFor="studio-agent"
                    className="font-label-sm text-label-sm text-outline whitespace-nowrap"
                  >
                    {t.desktop.agentLabel}
                  </label>
                  {agentScan &&
                  usableAgents(agentScan).length === 0 &&
                  agentChoice !== MCP_AGENT ? (
                    <Link
                      to="/app/settings"
                      className="font-label-md text-label-md font-medium text-primary underline underline-offset-2 whitespace-nowrap"
                    >
                      {t.desktop.noAgent} · {t.desktop.manageAgents}
                    </Link>
                  ) : (
                    <select
                      id="studio-agent"
                      value={agentChoice}
                      onChange={(e) => setAgentChoice(e.target.value)}
                      className="max-w-[220px] rounded-lg bg-surface-container-lowest px-2 py-1 font-label-md text-label-md text-on-surface ring-1 ring-outline-variant focus:outline-none focus:ring-2 focus:ring-primary"
                    >
                      {!agentChoice && <option value="">{t.desktop.agentLabel}</option>}
                      {usableAgents(agentScan).map((a) => (
                        <option key={a.id} value={a.id}>
                          {a.label}
                        </option>
                      ))}
                      <option value={MCP_AGENT}>{t.desktop.mcpAgentOption}</option>
                    </select>
                  )}
                </div>
              ) : (
                <div className="text-right hidden md:block whitespace-nowrap">
                  <span className="font-label-sm text-label-sm text-outline block">
                    {t.upload.estimatedCompute}
                  </span>
                  <span className="font-label-md text-label-md font-bold text-on-surface">
                    {t.upload.pipelineName} ({activeAi.model})
                  </span>
                </div>
              )}
              <div
                className="flex items-stretch w-full sm:w-auto min-h-[44px] rounded-full bg-primary text-on-primary shadow-xs overflow-hidden"
                role="group"
                aria-label={t.upload.processActionsAria}
              >
                <button
                  className="flex items-center justify-center gap-1.5 flex-1 sm:flex-initial pl-3.5 sm:pl-4 pr-3 whitespace-nowrap font-label-md text-xs sm:text-label-md font-medium hover:bg-primary-container transition-colors cursor-pointer"
                  type="button"
                  onClick={() => navigate({ to: "/app/clips" })}
                >
                  <span className="material-symbols-outlined text-[18px]">history</span>
                  <span>{t.upload.viewQueue}</span>
                </button>
                <span className="w-px my-2 bg-on-primary/30 shrink-0" aria-hidden="true"></span>
                <button
                  className="flex items-center justify-center gap-1.5 flex-1 sm:flex-initial pl-3 pr-4 sm:pr-5 whitespace-nowrap font-label-md text-xs sm:text-label-md font-medium hover:bg-primary-container transition-colors disabled:cursor-default cursor-pointer disabled:opacity-60"
                  id="start-ai-btn"
                  type="button"
                  onClick={startProcessing}
                  disabled={processState !== "idle" || cooldownLeft > 0}
                >
                  {processLabel ? (
                    <>
                      <span
                        className={`material-symbols-outlined text-[18px] ${processState === "running" ? "animate-spin" : ""}`}
                        style={{ fontVariationSettings: "'FILL' 1" }}
                      >
                        {processIcon}
                      </span>
                      <span>{processLabel}</span>
                    </>
                  ) : (
                    <>
                      <span>{t.upload.startProcessing}</span>
                      <span className="material-symbols-outlined text-[18px]">arrow_forward</span>
                    </>
                  )}
                </button>
              </div>
            </div>
          </div>
        </div>
      </div>
    </>
  );
}
