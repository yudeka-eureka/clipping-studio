import { useEffect, useRef, useState } from "react";
import { toast } from "sonner";

import type { Clip, Job } from "@/lib/api";
import { desktopApi, type Transcript } from "@/lib/desktop-api";
import { useI18n } from "@/lib/i18n";
import { isoLanguage, languageLabel } from "@/lib/languages";
import { clock, inClip } from "@/lib/transcript";

async function copyText(text: string): Promise<void> {
  try {
    await navigator.clipboard.writeText(text);
    return;
  } catch {
    // Some webviews refuse the async clipboard; the old way still works there.
  }
  const area = document.createElement("textarea");
  area.value = text;
  area.setAttribute("readonly", "");
  area.style.position = "fixed";
  area.style.opacity = "0";
  document.body.appendChild(area);
  area.select();
  const ok = document.execCommand("copy");
  area.remove();
  if (!ok) throw new Error("copy failed");
}

/**
 * Desktop: the whole-video transcript whisper made for the AI. Lines of the selected clip are
 * marked and scrolled into view. Give it `key={job.id}` so another project starts empty.
 */
export function TranscriptPanel({ job, clip }: { job: Job; clip: Clip | null }) {
  const { t, locale } = useI18n();
  // `undefined` while loading, `null` when there is none (yet).
  const [transcript, setTranscript] = useState<Transcript | null | undefined>(undefined);
  const [failed, setFailed] = useState(false);
  const scroller = useRef<HTMLDivElement | null>(null);

  // The transcript is written when whisper finishes, so look again each time the stage moves on.
  useEffect(() => {
    let live = true;
    desktopApi
      .getTranscript(job.id)
      .then((found) => {
        if (!live) return;
        setTranscript(found);
        setFailed(false);
      })
      .catch(() => {
        if (live) setFailed(true);
      });
    return () => {
      live = false;
    };
  }, [job.id, job.status]);

  const clipStart = clip?.start;
  useEffect(() => {
    const box = scroller.current;
    const first = box?.querySelector<HTMLElement>("[data-in-clip]");
    if (box && first) box.scrollTop = Math.max(0, first.offsetTop - 8);
  }, [clip?.id, clipStart, transcript]);

  const processing = job.status !== "done" && job.status !== "error";

  if (failed && !transcript) {
    return <Notice icon="error" text={t.project.transcriptLoadFailed} />;
  }
  if (transcript === undefined) {
    return (
      <div className="flex flex-col gap-2 p-4" aria-busy="true" aria-label={t.common.loading}>
        {[80, 95, 60, 90, 70].map((w, i) => (
          <div
            key={i}
            className="h-4 rounded bg-surface-container motion-safe:animate-pulse"
            style={{ width: `${w}%` }}
          />
        ))}
      </div>
    );
  }
  if (!transcript || transcript.lines.length === 0) {
    return processing ? (
      <Notice icon="hourglass_top" text={t.project.transcriptPending} />
    ) : (
      <Notice icon="voice_over_off" text={t.project.transcriptNone} />
    );
  }

  const language = transcript.language
    ? languageLabel(transcript.language, locale, transcript.language_name ?? undefined)
    : null;
  const firstInClip = transcript.lines.findIndex((l) => inClip(l, clip));

  const copy = async () => {
    const text = transcript.lines.map((l) => `[${clock(l.start)}] ${l.text}`).join("\n");
    try {
      await copyText(text);
      toast.success(t.project.transcriptCopied);
    } catch {
      toast.error(t.common.error);
    }
  };

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex items-center justify-between gap-2 border-b border-outline-variant/40 px-4 py-2">
        <div className="flex min-w-0 items-center gap-2 text-label-sm text-on-surface-variant">
          {language && (
            <span className="shrink-0 rounded-full bg-secondary-container px-2 py-0.5 font-medium text-on-secondary-container">
              {language}
            </span>
          )}
          <span className="truncate">
            {t.project.transcriptMeta
              .replace("{words}", transcript.words.toLocaleString(locale))
              .replace("{model}", transcript.model)}
          </span>
        </div>
        <button
          type="button"
          onClick={() => void copy()}
          className="inline-flex shrink-0 items-center gap-1 rounded-full px-2.5 py-1 text-label-sm font-medium text-primary hover:bg-surface-container-high focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary cursor-pointer"
        >
          <span className="material-symbols-outlined text-[16px]" aria-hidden="true">
            content_copy
          </span>
          {t.project.transcriptCopy}
        </button>
      </div>
      <div ref={scroller} className="relative min-h-0 flex-1 overflow-y-auto p-2">
        <ol
          className="flex flex-col gap-0.5"
          {...(transcript.language ? { lang: isoLanguage(transcript.language) } : {})}
        >
          {transcript.lines.map((line, i) => {
            const inside = inClip(line, clip);
            return (
              <li
                key={`${line.start}-${i}`}
                {...(inside ? { "data-in-clip": "" } : {})}
                className={`grid grid-cols-[3.5rem_1fr] gap-2 rounded-md px-2 py-1 font-body-sm text-body-sm ${
                  inside ? "bg-primary-fixed/50 text-on-primary-fixed" : "text-on-surface"
                }`}
              >
                <span className="pt-px font-mono text-[11px] leading-5 tabular-nums text-on-surface-variant">
                  {clock(line.start)}
                </span>
                <span dir="auto" className="leading-5 break-words">
                  {i === firstInClip && (
                    <span className="sr-only">{t.project.transcriptInClip}: </span>
                  )}
                  {line.text}
                </span>
              </li>
            );
          })}
        </ol>
      </div>
    </div>
  );
}

function Notice({ icon, text }: { icon: string; text: string }) {
  return (
    <div className="flex flex-1 flex-col items-center justify-center gap-2 p-6 text-center">
      <span className="material-symbols-outlined text-[28px] text-outline" aria-hidden="true">
        {icon}
      </span>
      <p className="max-w-xs font-body-sm text-body-sm text-on-surface-variant">{text}</p>
    </div>
  );
}
