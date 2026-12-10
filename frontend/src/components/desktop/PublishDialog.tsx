import { useEffect, useMemo, useState } from "react";
import { useNavigate } from "@tanstack/react-router";
import { openUrl } from "@tauri-apps/plugin-opener";
import { toast } from "sonner";

import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import type { Clip, ClipPublish, Job } from "@/lib/api";
import {
  desktopApi,
  type BufferChannels,
  type MediaHostView,
  type PublishMode,
} from "@/lib/desktop-api";
import { useI18n } from "@/lib/i18n";
import { defaultPostText, localToIso } from "@/lib/publishing";
import { BTN_PRIMARY, BTN_TONAL, INPUT, SELECT, errorText } from "./settings-styles";

const HOST_NAMES = { cloudinary: "Cloudinary", r2: "Cloudflare R2" } as const;

function LastPost({
  publish,
  onRefresh,
  refreshing,
}: {
  publish: ClipPublish;
  onRefresh: () => void;
  refreshing: boolean;
}) {
  const { t } = useI18n();
  const p = t.publishing;
  const status =
    publish.status === "uploading"
      ? p.statusUploading.replace("{pct}", String(Math.round((publish.progress ?? 0) * 100)))
      : publish.status === "posting"
        ? p.statusPosting
        : publish.status === "done"
          ? p.statusDone
          : `${p.statusError}${publish.error ? `: ${publish.error}` : ""}`;
  const hasPosts = publish.results.some((r) => r.ok);
  return (
    <div className="flex flex-col gap-2 rounded-xl bg-surface-container px-3 py-2">
      <div className="flex items-center justify-between gap-2">
        <span className="text-label-md text-on-surface">
          {p.last}: <span role="status">{status}</span>
        </span>
        {hasPosts && (
          <button type="button" className={BTN_TONAL} disabled={refreshing} onClick={onRefresh}>
            {p.refreshStatus}
          </button>
        )}
      </div>
      {publish.results.length > 0 && (
        <ul className="flex flex-col gap-1 text-body-sm text-on-surface-variant">
          {publish.results.map((r, i) => (
            <li key={`${r.channel_id}-${i}`} className="flex flex-wrap items-center gap-x-2">
              <span className="text-on-surface">
                {r.service} · {r.channel}
              </span>
              <span className={r.ok ? undefined : "text-error"}>
                {r.ok ? (r.status ?? "") : r.error}
              </span>
              {r.link && (
                <button
                  type="button"
                  className="text-primary underline-offset-2 hover:underline"
                  onClick={() => void openUrl(r.link as string)}
                >
                  {p.viewPost}
                </button>
              )}
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

/** Desktop posting: pick Buffer channels, text and timing; the core uploads and posts. */
export function PublishDialog({
  open,
  onOpenChange,
  job,
  clip,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  job: Job;
  clip: Clip;
}) {
  const { t } = useI18n();
  const p = t.publishing;
  const navigate = useNavigate();
  const [data, setData] = useState<BufferChannels | null>(null);
  const [host, setHost] = useState<MediaHostView | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [selected, setSelected] = useState<string[]>([]);
  const [text, setText] = useState("");
  const [mode, setMode] = useState<PublishMode>("addToQueue");
  const [dueLocal, setDueLocal] = useState("");
  const [submitting, setSubmitting] = useState(false);
  const [refreshing, setRefreshing] = useState(false);

  useEffect(() => {
    if (!open) return;
    setText(defaultPostText(clip));
    setLoadError(null);
    setData(null);
    let cancelled = false;
    void (async () => {
      const [channels, view] = await Promise.allSettled([
        desktopApi.bufferChannels(),
        desktopApi.getMediaHost(),
      ]);
      if (cancelled) return;
      if (view.status === "fulfilled") setHost(view.value);
      if (channels.status === "fulfilled") {
        setData(channels.value);
        const usable = channels.value.channels.filter(
          (c) => c.supportsVideo && !c.isDisconnected && !c.isLocked,
        );
        const only = usable.length === 1 ? usable[0] : undefined;
        setSelected(only ? [only.key] : []);
      } else {
        setLoadError(errorText(channels.reason));
      }
    })();
    return () => {
      cancelled = true;
    };
    // Reload only when the dialog opens for another clip, not on every clip progress update.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, clip.id]);

  const channels = useMemo(() => data?.channels ?? [], [data]);
  const usable = channels.filter((c) => c.supportsVideo && !c.isDisconnected && !c.isLocked);
  const busy = clip.publish?.status === "uploading" || clip.publish?.status === "posting";
  const hostName = host?.provider ? HOST_NAMES[host.provider] : null;
  const dueIso = mode === "customScheduled" ? localToIso(dueLocal) : null;
  const dueInvalid =
    mode === "customScheduled" && (!dueIso || new Date(dueIso).getTime() <= Date.now());
  const canSubmit = !submitting && !busy && Boolean(hostName) && selected.length > 0 && !dueInvalid;

  const toggle = (key: string) =>
    setSelected((prev) => (prev.includes(key) ? prev.filter((k) => k !== key) : [...prev, key]));

  const submit = async () => {
    setSubmitting(true);
    try {
      await desktopApi.publishClip(job.id, clip.id, {
        channel_ids: selected,
        text,
        mode,
        due_at: dueIso,
      });
      toast.success(p.started);
    } catch (err) {
      toast.error(errorText(err));
    } finally {
      setSubmitting(false);
    }
  };

  const refresh = async () => {
    setRefreshing(true);
    try {
      await desktopApi.refreshPublish(job.id, clip.id);
    } catch (err) {
      toast.error(errorText(err));
    } finally {
      setRefreshing(false);
    }
  };

  const goToSettings = () => {
    onOpenChange(false);
    void navigate({ to: "/app/settings", hash: "publishing" });
  };

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="max-h-[90vh] overflow-y-auto sm:max-w-lg">
        <DialogHeader>
          <DialogTitle>{p.dialogTitle.replace("{title}", clip.title)}</DialogTitle>
          {hostName && (
            <DialogDescription>{p.dialogDesc.replace("{host}", hostName)}</DialogDescription>
          )}
        </DialogHeader>

        {clip.publish && (
          <LastPost
            publish={clip.publish}
            onRefresh={() => void refresh()}
            refreshing={refreshing}
          />
        )}

        {host && !hostName && (
          <div className="flex items-center justify-between gap-2 rounded-xl bg-error-container px-3 py-2 text-body-sm text-on-error-container">
            <span>{p.noHost}</span>
            <button type="button" className={BTN_TONAL} onClick={goToSettings}>
              {p.openSettings}
            </button>
          </div>
        )}

        <fieldset className="flex flex-col gap-2">
          <legend className="mb-1 text-label-md text-on-surface-variant">{p.channels}</legend>
          {!data && !loadError && (
            <p className="text-body-sm text-on-surface-variant">{p.loadingChannels}</p>
          )}
          {(loadError || (data && usable.length === 0)) && (
            <div className="flex items-center justify-between gap-2 text-body-sm text-on-surface-variant">
              <span>{loadError ?? p.noChannels}</span>
              <button type="button" className={BTN_TONAL} onClick={goToSettings}>
                {p.openSettings}
              </button>
            </div>
          )}
          {data?.errors.map((e) => (
            <p key={e} className="text-body-sm text-error">
              {e}
            </p>
          ))}
          {channels.map((c) => {
            const disabled = !c.supportsVideo || c.isDisconnected || c.isLocked;
            const note =
              c.isDisconnected || c.isLocked ? p.disconnected : !c.supportsVideo ? p.noVideo : null;
            return (
              <label
                key={c.key}
                className="flex items-center gap-2 text-body-md text-on-surface has-[:disabled]:opacity-50"
              >
                <input
                  type="checkbox"
                  className="h-4 w-4 accent-primary"
                  disabled={disabled}
                  checked={selected.includes(c.key)}
                  onChange={() => toggle(c.key)}
                />
                <span className="min-w-0 truncate">
                  {c.displayName || c.name}{" "}
                  <span className="text-body-sm text-on-surface-variant">
                    {c.service}
                    {data && data.accounts.length > 1 ? ` · ${c.account}` : ""}
                    {note ? ` · ${note}` : ""}
                  </span>
                </span>
              </label>
            );
          })}
        </fieldset>

        <label className="flex flex-col gap-1 text-label-md text-on-surface-variant">
          {p.text}
          <textarea
            className={`${INPUT} h-28 py-2`}
            value={text}
            onChange={(e) => setText(e.target.value)}
          />
        </label>

        <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
          <label className="flex flex-col gap-1 text-label-md text-on-surface-variant">
            {p.when}
            <select
              className={SELECT}
              value={mode}
              onChange={(e) => setMode(e.target.value as PublishMode)}
            >
              <option value="addToQueue">{p.modeQueue}</option>
              <option value="shareNext">{p.modeNext}</option>
              <option value="shareNow">{p.modeNow}</option>
              <option value="customScheduled">{p.modeCustom}</option>
            </select>
          </label>
          {mode === "customScheduled" && (
            <div className="flex flex-col gap-1">
              <label className="flex flex-col gap-1 text-label-md text-on-surface-variant">
                {p.dueAt}
                <input
                  className={INPUT}
                  type="datetime-local"
                  value={dueLocal}
                  aria-invalid={Boolean(dueLocal) && dueInvalid}
                  aria-describedby={dueLocal && dueInvalid ? "publish-due-error" : undefined}
                  onChange={(e) => setDueLocal(e.target.value)}
                />
              </label>
              {dueLocal && dueInvalid && (
                <span id="publish-due-error" className="text-body-sm text-error">
                  {p.dueInvalid}
                </span>
              )}
            </div>
          )}
        </div>

        <DialogFooter className="gap-2">
          <button type="button" className={BTN_TONAL} onClick={() => onOpenChange(false)}>
            {t.common.close}
          </button>
          <button
            type="button"
            className={BTN_PRIMARY}
            disabled={!canSubmit}
            onClick={() => void submit()}
          >
            {submitting
              ? p.submitting
              : selected.length > 0
                ? p.submit.replace("{count}", String(selected.length))
                : p.pickChannel}
          </button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
