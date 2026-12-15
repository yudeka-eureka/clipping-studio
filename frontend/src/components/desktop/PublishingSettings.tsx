import { useEffect, useState } from "react";
import { toast } from "sonner";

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
  desktopApi,
  type BufferAccount,
  type MediaHostProvider,
  type MediaHostView,
} from "@/lib/desktop-api";
import { useI18n } from "@/lib/i18n";
import { BTN_PRIMARY, BTN_TONAL, INPUT, SELECT, errorText } from "./settings-styles";
import { Section } from "./settings-ui";

const HOST_NAMES: Record<MediaHostProvider, string> = {
  cloudinary: "Cloudinary",
  r2: "Cloudflare R2",
};

interface Field {
  name: string;
  secret?: boolean;
}

const FIELDS: Record<MediaHostProvider, Field[]> = {
  cloudinary: [{ name: "cloud_name" }, { name: "api_key" }, { name: "api_secret", secret: true }],
  r2: [
    { name: "account_id" },
    { name: "access_key_id" },
    { name: "secret_access_key", secret: true },
    { name: "bucket" },
    { name: "public_url" },
  ],
};

/** Form values for `which`: stored non-secret fields, secrets always blank. */
function formFrom(view: MediaHostView, which: MediaHostProvider): Record<string, string> {
  const stored = view[which] as unknown as Record<string, unknown>;
  return Object.fromEntries(
    FIELDS[which].map((f) => [f.name, f.secret ? "" : String(stored[f.name] ?? "")]),
  );
}

/** Settings → Publikasi: Buffer accounts and the video host clips are uploaded to. */
export function PublishingSettings() {
  const { t } = useI18n();
  const p = t.publishing;
  const [accounts, setAccounts] = useState<BufferAccount[]>([]);
  const [label, setLabel] = useState("");
  const [apiKey, setApiKey] = useState("");
  const [adding, setAdding] = useState(false);
  const [removing, setRemoving] = useState<BufferAccount | null>(null);
  const [host, setHost] = useState<MediaHostView | null>(null);
  const [provider, setProvider] = useState<MediaHostProvider>("cloudinary");
  const [form, setForm] = useState<Record<string, string>>({});
  const [busy, setBusy] = useState(false);

  const labels: Record<string, string> = {
    cloud_name: "Cloud name",
    api_key: "API key",
    api_secret: "API secret",
    account_id: "Account ID",
    access_key_id: "Access key ID",
    secret_access_key: "Secret access key",
    bucket: "Bucket",
    public_url: p.publicUrl,
  };
  const fillForm = (view: MediaHostView, which: MediaHostProvider) =>
    setForm(formFrom(view, which));

  useEffect(() => {
    void (async () => {
      try {
        const [acc, view] = await Promise.all([
          desktopApi.bufferAccounts(),
          desktopApi.getMediaHost(),
        ]);
        setAccounts(acc.accounts);
        setHost(view);
        const active = view.provider || "cloudinary";
        setProvider(active);
        setForm(formFrom(view, active));
      } catch (err) {
        toast.error(errorText(err));
      }
    })();
  }, []);

  const addAccount = async () => {
    setAdding(true);
    try {
      const res = await desktopApi.addBufferAccount(label, apiKey);
      setAccounts(res.accounts);
      setLabel("");
      setApiKey("");
      toast.success(p.accountAdded.replace("{label}", res.added.label));
    } catch (err) {
      toast.error(errorText(err));
    } finally {
      setAdding(false);
    }
  };

  const removeAccount = async (account: BufferAccount) => {
    try {
      setAccounts((await desktopApi.removeBufferAccount(account.id)).accounts);
    } catch (err) {
      toast.error(errorText(err));
    }
  };

  const switchProvider = (next: MediaHostProvider) => {
    setProvider(next);
    if (host) fillForm(host, next);
  };

  const run = async (action: () => Promise<void>) => {
    setBusy(true);
    try {
      await action();
    } catch (err) {
      toast.error(errorText(err));
    } finally {
      setBusy(false);
    }
  };

  const stored = host?.[provider];
  const hasSecret = (f: Field) =>
    Boolean(stored && (stored as unknown as Record<string, unknown>)[`has_${f.name}`]);

  return (
    <Section id="publishing" icon="share" title={p.title} description={p.desc}>
      <div className="flex flex-col gap-space-sm">
        <h3 className="text-title-sm font-medium text-on-surface">{p.bufferTitle}</h3>
        {accounts.length === 0 ? (
          <p className="text-body-sm text-on-surface-variant">{p.noAccounts}</p>
        ) : (
          <ul className="flex flex-col gap-2">
            {accounts.map((a) => (
              <li
                key={a.id}
                className="flex items-center justify-between gap-space-sm rounded-xl bg-surface-container-lowest px-3 py-2 ring-1 ring-outline-variant"
              >
                <span className="min-w-0 truncate text-body-md text-on-surface">
                  {a.label}{" "}
                  <span className="text-body-sm text-on-surface-variant">{a.key_hint}</span>
                </span>
                <button type="button" className={BTN_TONAL} onClick={() => setRemoving(a)}>
                  {p.removeAccount}
                </button>
              </li>
            ))}
          </ul>
        )}
        <div className="grid grid-cols-1 gap-2 sm:grid-cols-[1fr_1.4fr_auto] sm:items-end">
          <label className="flex flex-col gap-1 text-label-md text-on-surface-variant">
            {p.accountLabel}
            <input className={INPUT} value={label} onChange={(e) => setLabel(e.target.value)} />
          </label>
          <label className="flex flex-col gap-1 text-label-md text-on-surface-variant">
            {p.apiKey}
            <input
              className={INPUT}
              type="password"
              autoComplete="off"
              value={apiKey}
              onChange={(e) => setApiKey(e.target.value)}
            />
          </label>
          <button
            type="button"
            className={BTN_PRIMARY}
            disabled={adding || !apiKey.trim()}
            onClick={() => void addAccount()}
          >
            {adding ? p.checkingKey : p.addAccount}
          </button>
        </div>
        <span className="text-body-sm text-on-surface-variant">{p.apiKeyHint}</span>
      </div>

      <div className="flex flex-col gap-space-sm border-t border-outline-variant pt-space-md">
        <h3 className="text-title-sm font-medium text-on-surface">{p.hostTitle}</h3>
        <p className="text-body-sm text-on-surface-variant" role="status">
          {host?.provider ? p.hostActive.replace("{name}", HOST_NAMES[host.provider]) : p.hostNone}
        </p>
        <div className="grid grid-cols-1 gap-space-sm sm:grid-cols-2">
          <label className="flex flex-col gap-1 text-label-md text-on-surface-variant sm:col-span-2">
            {p.provider}
            <select
              className={SELECT}
              value={provider}
              onChange={(e) => switchProvider(e.target.value as MediaHostProvider)}
            >
              <option value="cloudinary">Cloudinary</option>
              <option value="r2">Cloudflare R2</option>
            </select>
          </label>
          {FIELDS[provider].map((f) => {
            const hintId = f.name === "public_url" ? "media-host-public-url-hint" : undefined;
            return (
              <div key={f.name} className="flex flex-col gap-1">
                <label className="flex flex-col gap-1 text-label-md text-on-surface-variant">
                  {labels[f.name]}
                  <input
                    className={INPUT}
                    type={f.secret ? "password" : "text"}
                    autoComplete="off"
                    aria-describedby={hintId}
                    placeholder={f.secret && hasSecret(f) ? p.secretKept : undefined}
                    value={form[f.name] ?? ""}
                    onChange={(e) => setForm((prev) => ({ ...prev, [f.name]: e.target.value }))}
                  />
                </label>
                {hintId && (
                  <span id={hintId} className="text-body-sm text-on-surface-variant">
                    {p.publicUrlHint}
                  </span>
                )}
              </div>
            );
          })}
        </div>
        <div className="flex flex-wrap gap-2">
          <button
            type="button"
            className={BTN_PRIMARY}
            disabled={busy}
            onClick={() =>
              void run(async () => {
                const view = await desktopApi.saveMediaHost(provider, form);
                setHost(view);
                fillForm(view, provider);
                toast.success(p.hostSaved);
              })
            }
          >
            {p.saveHost}
          </button>
          <button
            type="button"
            className={BTN_TONAL}
            disabled={busy || !stored?.configured}
            onClick={() =>
              void run(async () => {
                toast.success((await desktopApi.testMediaHost(provider)).message);
              })
            }
          >
            {p.testHost}
          </button>
          {stored?.configured && (
            <button
              type="button"
              className={BTN_TONAL}
              disabled={busy}
              onClick={() =>
                void run(async () => {
                  const view = await desktopApi.removeMediaHost(provider);
                  setHost(view);
                  fillForm(view, provider);
                  toast.success(p.hostRemoved);
                })
              }
            >
              {p.removeHost}
            </button>
          )}
        </div>
      </div>

      <AlertDialog open={removing !== null} onOpenChange={(open) => !open && setRemoving(null)}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>
              {p.removeAccountTitle.replace("{label}", removing?.label ?? "")}
            </AlertDialogTitle>
            <AlertDialogDescription>{p.removeAccountDesc}</AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>{t.common.cancel}</AlertDialogCancel>
            <AlertDialogAction
              className="bg-error text-on-error hover:bg-error/90"
              onClick={() => removing && void removeAccount(removing)}
            >
              {p.removeAccount}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </Section>
  );
}
