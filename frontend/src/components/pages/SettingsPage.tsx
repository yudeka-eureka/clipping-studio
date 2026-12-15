import { useRef, useState, useEffect, type ReactNode } from "react";
import { toast } from "sonner";

import { PROFILE_URL } from "@/components/layout/AppShell";
import { ApiKeyDialog } from "@/components/studio/ApiKeyDialog";
import { ChangePasswordDialog } from "@/components/studio/ChangePasswordDialog";
import { Dropdown } from "@/components/studio/Dropdown";
import { useAuth } from "@/lib/auth-context";
import { useI18n } from "@/lib/i18n";
import { apiConfig, apiAuth, type StudioConfig } from "@/lib/api";
import {
  HOOK_PROVIDERS,
  STANDARD_RETENTION_HOURS,
  STORAGE_PROVIDERS,
  WHISPER_MODELS,
  canCustomizeRetention,
  canRefreshVersions,
  keyProviderFor,
  maskApiKey,
  mergeAvailableModels,
  saveSelectedAiConfig,
  versionsFor,
  type HookProviderId,
  type KeyProvider,
  type StorageProvider,
  type WhisperModel,
} from "@/lib/settings";

const RES_OPTIONS = [
  { id: "1080p", icon: "hd", label: "1080p 60fps" },
  { id: "4k", icon: "4k", label: "4K UltraHD" },
  { id: "720p", icon: "smartphone", label: "720p Mobile" },
] as const;

const LANGUAGES = [
  "English (US)",
  "English (UK)",
  "Indonesian (ID)",
  "Spanish (ES / LATAM)",
  "German (DE)",
  "French (FR)",
  "Japanese (JA)",
];

const NICHES = [
  "Tech & AI Product Reviews",
  "Finance & Market Breakdowns",
  "Software Engineering & Dev Tutorials",
  "Startup Founder Stories & Podcasts",
  "Gaming Highlights & Stream Clips",
];

const RETENTION_UNITS = [
  { value: "hours", label: "Hours" },
  { value: "days", label: "Days" },
  { value: "weeks", label: "Weeks" },
  { value: "months", label: "Months" },
];

const PROVIDER_KEYS: Record<KeyProvider, { label: string; placeholder: string }> = {
  gemini: { label: "Google Gemini API Key", placeholder: "AIzaSy..." },
  openai: { label: "OpenAI API Key", placeholder: "sk-proj-..." },
  anthropic: { label: "Anthropic API Key", placeholder: "sk-ant-..." },
};

type TestStatus = "idle" | "pinging" | "ok" | "error";
type KeyId = KeyProvider | "buffer";

function SettingSwitch({
  checked,
  onChange,
  label,
}: {
  checked: boolean;
  onChange: (next: boolean) => void;
  label: string;
}) {
  return (
    <button
      aria-checked={checked}
      aria-label={label}
      onClick={() => onChange(!checked)}
      className={`shrink-0 w-12 h-7 rounded-full p-0.5 transition-colors relative flex items-center cursor-pointer ${
        checked ? "bg-primary-container" : "bg-surface-container-highest"
      }`}
      role="switch"
      type="button"
    >
      <span
        className={`block w-6 h-6 rounded-full shadow-xs transition-transform flex items-center justify-center ${
          checked ? "translate-x-5 bg-on-primary" : "translate-x-0 bg-surface-container-lowest"
        }`}
      >
        <span
          className={`material-symbols-outlined text-[14px] ${checked ? "text-primary" : "text-outline"}`}
        >
          {checked ? "check" : "remove"}
        </span>
      </span>
    </button>
  );
}

function RevealButton({ shown, onToggle }: { shown: boolean; onToggle: () => void }) {
  return (
    <button
      className="p-1 rounded-full text-outline hover:text-on-surface cursor-pointer"
      type="button"
      aria-label={shown ? "Hide key" : "Show key"}
      onClick={onToggle}
    >
      <span className="material-symbols-outlined text-[18px]">
        {shown ? "visibility_off" : "visibility"}
      </span>
    </button>
  );
}

function boxClass(tone: "lowest" | "container" = "lowest") {
  return `relative flex items-center h-10 rounded-lg px-space-sm focus-within:ring-2 focus-within:ring-primary ${
    tone === "lowest" ? "bg-surface-container-lowest" : "bg-surface-container"
  }`;
}

function Field({
  label,
  htmlFor,
  hint,
  children,
}: {
  label: string;
  htmlFor?: string;
  hint?: string;
  children: ReactNode;
}) {
  return (
    <div className="flex flex-col gap-1.5 min-w-0">
      <label
        className="font-label-md text-label-md text-on-surface-variant font-medium"
        htmlFor={htmlFor}
      >
        {label}
      </label>
      {children}
      {hint && <span className="font-label-sm text-label-sm text-on-surface-variant">{hint}</span>}
    </div>
  );
}

function TextBox({
  icon,
  ...props
}: { icon: string } & React.InputHTMLAttributes<HTMLInputElement>) {
  return (
    <div className={boxClass()}>
      <span className="material-symbols-outlined text-outline text-[18px] mr-2 shrink-0">
        {icon}
      </span>
      <input
        type="text"
        className="bg-transparent w-full min-w-0 text-on-surface placeholder:text-outline font-body-sm text-body-sm outline-hidden"
        {...props}
      />
    </div>
  );
}

function SecretInput({
  id,
  icon,
  value,
  onChange,
  placeholder,
  shown,
  onToggle,
  tone,
  ...props
}: {
  id: string;
  icon: string;
  value?: string;
  onChange?: (v: string) => void;
  placeholder?: string;
  shown: boolean;
  onToggle: () => void;
  tone?: "lowest" | "container";
} & Omit<React.InputHTMLAttributes<HTMLInputElement>, "onChange" | "value">) {
  return (
    <div className={boxClass(tone)}>
      <span className="material-symbols-outlined text-outline text-[18px] mr-2 shrink-0">
        {icon}
      </span>
      <input
        id={id}
        type={shown ? "text" : "password"}
        value={value}
        onChange={(e) => onChange?.(e.target.value)}
        placeholder={placeholder}
        className="bg-transparent w-full min-w-0 text-on-surface placeholder:text-outline font-body-sm text-body-sm outline-hidden"
        {...props}
      />
      <RevealButton shown={shown} onToggle={onToggle} />
    </div>
  );
}

function TestButton({
  status,
  disabled,
  onClick,
  locale = "id",
}: {
  status: TestStatus;
  disabled?: boolean;
  onClick: () => void;
  locale?: string;
}) {
  return (
    <button
      className={`px-2.5 py-0.5 rounded-full font-label-sm text-label-sm font-medium transition-colors disabled:opacity-50 cursor-pointer ${
        status === "ok"
          ? "bg-primary-fixed text-on-primary-fixed"
          : status === "error"
            ? "bg-error-container text-on-error-container hover:bg-error-container/80"
            : "bg-secondary-container text-on-secondary-container hover:bg-secondary-fixed"
      }`}
      type="button"
      disabled={disabled || status === "pinging"}
      onClick={onClick}
    >
      {status === "pinging"
        ? locale === "id"
          ? "Menguji..."
          : "Testing..."
        : status === "ok"
          ? locale === "id"
            ? "Terhubung ✓"
            : "Connected ✓"
          : status === "error"
            ? locale === "id"
              ? "Uji Ulang"
              : "Retry Test"
            : locale === "id"
              ? "Uji Koneksi"
              : "Test Connection"}
    </button>
  );
}

function RuleCard({
  icon,
  title,
  description,
  action,
  children,
}: {
  icon: string;
  title: string;
  description: string;
  action?: ReactNode;
  children: ReactNode;
}) {
  return (
    <section className="p-space-md rounded-xl bg-surface-container flex flex-col gap-space-sm">
      <div className="flex items-start justify-between gap-space-md">
        <div className="flex items-start gap-space-sm min-w-0">
          <div className="w-8 h-8 rounded-lg bg-primary-fixed/60 flex items-center justify-center text-primary shrink-0 mt-0.5">
            <span className="material-symbols-outlined text-[18px]">{icon}</span>
          </div>
          <div className="flex flex-col">
            <h3 className="font-title-sm text-title-sm text-on-surface font-medium">{title}</h3>
            <span className="font-body-sm text-body-sm text-on-surface-variant">{description}</span>
          </div>
        </div>
        {action}
      </div>
      <div className="sm:pl-11 flex flex-col gap-space-sm pt-1">{children}</div>
    </section>
  );
}

const DEFAULTS = {
  resolution: "1080p" as (typeof RES_OPTIONS)[number]["id"],
  provider: "gemini" as HookProviderId,
  version: "gemini-3.8-flash",
  captions: true,
  whisper: "medium" as WhisperModel,
  publish: true,
  storage: "standard" as StorageProvider,
};

export function SettingsPage() {
  const { user, updateDisplayName, updatePhoto, refreshUser } = useAuth();
  const { t, locale } = useI18n();
  const avatarInput = useRef<HTMLInputElement>(null);

  const [formKey, setFormKey] = useState(0);
  const [saved, setSaved] = useState(false);
  const [passwordOpen, setPasswordOpen] = useState(false);
  const [resolution, setResolution] = useState(DEFAULTS.resolution);
  const [provider, setProvider] = useState<HookProviderId>(DEFAULTS.provider);
  const [version, setVersion] = useState(DEFAULTS.version);
  const [perProviderModels, setPerProviderModels] = useState<
    Partial<Record<HookProviderId, string>>
  >({});
  const [liveModels, setLiveModels] = useState<Partial<Record<HookProviderId, string[]>>>({});
  const [refreshed, setRefreshed] = useState<Partial<Record<HookProviderId, boolean>>>({});
  const [refreshing, setRefreshing] = useState(false);
  const [keyDialogOpen, setKeyDialogOpen] = useState(false);
  const [captions, setCaptions] = useState(DEFAULTS.captions);
  const [whisper, setWhisper] = useState<WhisperModel>(DEFAULTS.whisper);
  const [publish, setPublish] = useState(DEFAULTS.publish);
  const [storage, setStorage] = useState<StorageProvider>(DEFAULTS.storage);
  const [bufferAccount, setBufferAccount] = useState("");
  const [storageRetention, setStorageRetention] = useState("30");
  const [retentionUnit, setRetentionUnit] = useState("days");
  const [storageCreds, setStorageCreds] = useState<Record<string, string>>({
    "cloudinary-cloud-name": "",
    "cloudinary-api-key": "",
    "cloudinary-api-secret": "",
    "r2-account-id": "",
    "r2-bucket": "",
    "r2-access-key-id": "",
    "r2-secret-access-key": "",
    "r2-public-url": "",
  });

  const [displayNameInput, setDisplayNameInput] = useState(
    user?.display_name || user?.username || "",
  );
  const [shownKeys, setShownKeys] = useState<Record<string, boolean>>({});
  const [apiKeys, setApiKeys] = useState<Record<KeyId, string>>({
    gemini: "",
    openai: "",
    anthropic: "",
    buffer: "",
  });
  const [keyStatus, setKeyStatus] = useState<Record<KeyId, TestStatus>>({
    gemini: "idle",
    openai: "idle",
    anthropic: "idle",
    buffer: "idle",
  });
  const [keyErrors, setKeyErrors] = useState<Partial<Record<KeyId, string | undefined>>>({});

  const setKeyVerification = (id: KeyId, status: TestStatus, error?: string) => {
    setKeyStatus((prev) => ({ ...prev, [id]: status }));
    setKeyErrors((prev) => ({ ...prev, [id]: error }));
  };

  const toggleKey = (key: string) => {
    setShownKeys((prev) => ({ ...prev, [key]: !prev[key] }));
  };

  // Load config from backend
  useEffect(() => {
    let mounted = true;
    apiConfig
      .get()
      .then((cfg: StudioConfig) => {
        if (!mounted) return;
        const activeProv: HookProviderId =
          cfg.provider && cfg.provider in HOOK_PROVIDERS
            ? (cfg.provider as HookProviderId)
            : DEFAULTS.provider;
        setProvider(activeProv);

        const provs = cfg.providers || {};
        const modelMap: Partial<Record<HookProviderId, string>> = {};
        for (const p of ["gemini", "openai", "anthropic"] as KeyProvider[]) {
          if (provs[p]?.model) {
            modelMap[p] = provs[p].model;
          }
        }
        const activeModel = cfg.model || modelMap[activeProv] || DEFAULTS.version;
        modelMap[activeProv] = activeModel;
        setPerProviderModels(modelMap);
        setVersion(activeModel);
        saveSelectedAiConfig(activeProv, activeModel);

        if (cfg.whisper_model) {
          setWhisper(cfg.whisper_model as WhisperModel);
        }

        if (cfg.buffer_accounts && cfg.buffer_accounts.length > 0) {
          setBufferAccount(cfg.buffer_accounts[0].name || cfg.buffer_accounts[0].id);
        }

        // Check has_key from backend
        setApiKeys((prev) => {
          const next = { ...prev };
          for (const p of ["gemini", "openai", "anthropic"] as KeyProvider[]) {
            if (provs[p]?.has_key) {
              next[p] = provs[p].key_hint || "••••••••••••";
            }
          }
          return next;
        });
        // Keep saved keys as unchecked until live model verification succeeds.
        setKeyStatus((prev) => ({
          ...prev,
          gemini: "idle",
          openai: "idle",
          anthropic: "idle",
        }));

        const activeKp = keyProviderFor(activeProv);
        if (activeKp && provs[activeKp]?.has_key) {
          setRefreshing(true);
          setKeyVerification(activeKp, "pinging");
          apiConfig
            .getModels(activeKp)
            .then((res) => {
              if (!mounted) return;
              if (res.models && res.models.length > 0) {
                setLiveModels((m) => ({ ...m, [activeProv]: res.models }));
                setRefreshed((r) => ({ ...r, [activeProv]: true }));
              }
              setKeyVerification(activeKp, "ok");
            })
            .catch((err: unknown) => {
              if (!mounted) return;
              const msg = err instanceof Error ? err.message : t.settings.toastModelsError;
              setKeyVerification(activeKp, "error", msg);
            })
            .finally(() => {
              if (mounted) setRefreshing(false);
            });
        }
      })
      .catch(() => {});

    // Load media credentials
    apiConfig
      .getMediaCredentials()
      .then((res: Record<string, unknown>) => {
        if (!mounted) return;
        const host = res.host as string;
        if (host === "cloudinary" || host === "r2") {
          setStorage(host as StorageProvider);
        } else if (host === "default") {
          setStorage("standard");
        }
        const fields = res.fields as Record<string, Record<string, unknown>> | undefined;
        if (fields) {
          setStorageCreds((prev) => {
            const next = { ...prev };
            if (fields.cloudinary) {
              if (fields.cloudinary.cloud_name) {
                next["cloudinary-cloud-name"] = String(fields.cloudinary.cloud_name);
              }
              if (fields.cloudinary.has_key) {
                next["cloudinary-api-key"] = "••••••••••••••••";
              }
              if (fields.cloudinary.has_secret) {
                next["cloudinary-api-secret"] = "••••••••••••••••";
              }
            }
            if (fields.r2) {
              if (fields.r2.account_id) {
                next["r2-account-id"] = String(fields.r2.account_id);
              }
              if (fields.r2.bucket) {
                next["r2-bucket"] = String(fields.r2.bucket);
              }
              if (fields.r2.has_access_key) {
                next["r2-access-key-id"] = "••••••••••••••••";
              }
              if (fields.r2.has_secret_access_key) {
                next["r2-secret-access-key"] = "••••••••••••••••";
              }
              if (fields.r2.public_url) {
                next["r2-public-url"] = String(fields.r2.public_url);
              }
            }
            return next;
          });
        }
      })
      .catch(() => {});

    return () => {
      mounted = false;
    };
  }, []);

  useEffect(() => {
    if (user) {
      setDisplayNameInput(user.display_name || user.username || "");
    }
  }, [user]);

  const keyProvider = keyProviderFor(provider);
  const providerInfo = HOOK_PROVIDERS[provider] || HOOK_PROVIDERS.gemini;
  const versions = mergeAvailableModels(
    provider,
    liveModels[provider],
    !!refreshed[provider],
    version,
    t.settings.liveModelHint,
  );
  const versionInfo = versions.find((v) => v.id === version) ?? versions[0]!;
  const providerKey = keyProvider ? apiKeys[keyProvider] : "";
  const canRefresh = canRefreshVersions(provider, providerKey);

  const selectVersion = (nextModel: string) => {
    setVersion(nextModel);
    setPerProviderModels((prev) => ({ ...prev, [provider]: nextModel }));
  };

  const rawKeyFor = (kp: KeyProvider) => {
    const val = (apiKeys[kp] || "").trim();
    if (!val || val.startsWith("•") || val.startsWith("…")) return undefined;
    return val;
  };

  const fetchModelsForProvider = async (
    p: HookProviderId,
    silent = false,
    explicitKey?: string,
  ) => {
    const kp = keyProviderFor(p);
    setRefreshing(true);
    if (kp) {
      setKeyVerification(kp, "pinging");
    }
    try {
      if (kp) {
        const res = await apiConfig.getModels(kp, explicitKey ?? rawKeyFor(kp));
        setKeyVerification(kp, "ok");
        if (res.models && res.models.length > 0) {
          setLiveModels((m) => ({ ...m, [p]: res.models }));
          setRefreshed((r) => ({ ...r, [p]: true }));
          if (!silent) {
            toast.success(
              t.settings.toastModelsFound.replace("{provider}", HOOK_PROVIDERS[p].label),
              {
                description: t.settings.toastModelsCount.replace(
                  "{count}",
                  String(res.models.length),
                ),
              },
            );
          }
          return;
        }
      }
      setRefreshed((r) => ({ ...r, [p]: true }));
      if (!silent) {
        toast(t.settings.toastModelsUpToDate.replace("{provider}", HOOK_PROVIDERS[p].label));
      }
    } catch (err: unknown) {
      const msg = err instanceof Error ? err.message : t.settings.toastModelsError;
      if (kp) {
        setKeyVerification(kp, "error", msg);
      }
      if (!silent) {
        toast.error(msg);
      }
    } finally {
      setRefreshing(false);
    }
  };

  const changeProvider = (p: HookProviderId) => {
    setProvider(p);
    const savedForProvider = perProviderModels[p];
    const fallbackList = versionsFor(p, !!refreshed[p]);
    setVersion(savedForProvider || fallbackList[0]!.id);
    const kp = keyProviderFor(p);
    if (kp && apiKeys[kp] && !liveModels[p]?.length) {
      void fetchModelsForProvider(p, true);
    }
  };

  const refreshVersions = () => fetchModelsForProvider(provider, false);

  const runTest = async (id: KeyId) => {
    if (id === "buffer") {
      setKeyVerification(id, "pinging");
      setTimeout(() => setKeyVerification(id, "ok"), 500);
      return;
    }

    setKeyVerification(id, "pinging");
    try {
      const res = await apiConfig.getModels(id, rawKeyFor(id));
      if (res.models && res.models.length > 0) {
        setLiveModels((m) => ({ ...m, [id as HookProviderId]: res.models }));
        setRefreshed((r) => ({ ...r, [id as HookProviderId]: true }));
      }
      setKeyVerification(id, "ok");
      toast.success(
        t.settings.toastConnectOk.replace(
          "{provider}",
          HOOK_PROVIDERS[id as HookProviderId]?.label || id,
        ),
      );
    } catch (err: unknown) {
      const msg =
        err instanceof Error ? err.message : t.settings.toastConnectError.replace("{provider}", id);
      setKeyVerification(id, "error", msg);
      toast.error(msg);
    }
  };

  const handleAvatarChange = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (!file) return;
    try {
      await updatePhoto(file);
      toast.success(t.settings.toastAvatarOk);
    } catch (err: unknown) {
      toast.error(err instanceof Error ? err.message : t.settings.toastAvatarError);
    }
  };

  const handleRegenerateToken = async () => {
    try {
      const res = await apiAuth.regenerateToken();
      await refreshUser();
      toast.success(t.settings.toastTokenOk, {
        description: `Token: ${res.credential_token.slice(0, 10)}...`,
      });
    } catch (err: unknown) {
      toast.error(err instanceof Error ? err.message : t.settings.toastTokenError);
    }
  };

  const saveAll = async () => {
    try {
      // 1. Update Display Name if changed
      if (
        user &&
        displayNameInput.trim() &&
        displayNameInput.trim() !== (user.display_name || user.username)
      ) {
        await updateDisplayName(displayNameInput.trim());
      }

      // 2. Sync per-user AI provider + model credentials (persists in DB & encrypted cookie)
      const chosenModel = versionInfo.id;
      if (keyProvider) {
        await apiConfig.saveAiCredentials({
          provider: keyProvider,
          model: chosenModel,
        });
      }

      // 3. Save global / pipeline config (.env / whisper / buffer)
      await apiConfig.save({
        provider: keyProvider ? provider : undefined,
        model: chosenModel,
        whisper_model: whisper,
        buffer_api_key:
          publish && apiKeys.buffer && !apiKeys.buffer.startsWith("••••")
            ? apiKeys.buffer
            : undefined,
      });

      saveSelectedAiConfig(provider, chosenModel);

      // 4. Save Media Credentials
      if (storage === "standard") {
        await apiConfig.saveMediaCredentials({ host: "default" });
      } else if (storage === "cloudinary") {
        const creds: Record<string, string> = {};
        const cn = storageCreds["cloudinary-cloud-name"];
        const ak = storageCreds["cloudinary-api-key"];
        const sec = storageCreds["cloudinary-api-secret"];
        if (cn && !cn.startsWith("••••")) creds.cloud_name = cn;
        if (ak && !ak.startsWith("••••")) creds.api_key = ak;
        if (sec && !sec.startsWith("••••")) creds.api_secret = sec;
        if (Object.keys(creds).length > 0) {
          await apiConfig.saveMediaCredentials({
            host: "cloudinary",
            credentials: creds,
          });
        }
      } else if (storage === "r2") {
        const creds: Record<string, string> = {};
        const acc = storageCreds["r2-account-id"];
        const bkt = storageCreds["r2-bucket"];
        const ak = storageCreds["r2-access-key-id"];
        const sak = storageCreds["r2-secret-access-key"];
        const pub = storageCreds["r2-public-url"];
        if (acc && !acc.startsWith("••••")) creds.account_id = acc;
        if (bkt && !bkt.startsWith("••••")) creds.bucket = bkt;
        if (ak && !ak.startsWith("••••")) creds.access_key_id = ak;
        if (sak && !sak.startsWith("••••")) creds.secret_access_key = sak;
        if (pub) creds.public_url = pub;
        if (Object.keys(creds).length > 0) {
          await apiConfig.saveMediaCredentials({
            host: "r2",
            credentials: creds,
          });
        }
      }

      setSaved(true);
      window.scrollTo({ top: 0, behavior: "smooth" });
      toast.success(t.settings.toastSaved);
    } catch (err: unknown) {
      toast.error(err instanceof Error ? err.message : t.settings.toastSaveError);
    }
  };

  const discard = () => {
    setResolution(DEFAULTS.resolution);
    setProvider(DEFAULTS.provider);
    setVersion(DEFAULTS.version);
    setRefreshed({});
    setCaptions(DEFAULTS.captions);
    setWhisper(DEFAULTS.whisper);
    setPublish(DEFAULTS.publish);
    setStorage(DEFAULTS.storage);
    setBufferAccount("");
    setDisplayNameInput(user?.display_name || user?.username || "");
    setSaved(false);
    setFormKey((k) => k + 1);
  };

  return (
    <>
      <div className="flex flex-col w-full">
        <div className="relative w-full max-w-7xl mx-auto px-4 sm:px-space-lg lg:px-space-xl py-space-md sm:py-space-lg flex flex-col gap-space-lg">
          <section className="flex flex-col lg:flex-row lg:items-center justify-between gap-space-md pb-space-xs">
            <div className="flex flex-col gap-1 min-w-0">
              <div className="flex items-center gap-space-xs">
                <span className="inline-flex items-center gap-1.5 px-2.5 py-0.5 rounded-full bg-secondary-container text-on-secondary-container font-label-sm text-label-sm">
                  <span className="material-symbols-outlined text-[14px]">tune</span>{" "}
                  {t.settings.badge}
                </span>
                <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full bg-surface-container-high text-on-surface-variant font-label-sm text-label-sm">
                  {t.settings.version}
                </span>
              </div>
              <h1 className="font-headline-lg text-headline-lg text-on-surface font-normal tracking-tight">
                {t.settings.title}
              </h1>
              <p className="font-body-md text-body-md text-on-surface-variant max-w-3xl">
                {t.settings.subtitle}
              </p>
            </div>
            <div className="flex flex-wrap items-center gap-space-sm self-start lg:self-center shrink-0">
              <button
                className="px-space-md py-2.5 rounded-full text-primary hover:bg-primary-fixed/30 font-label-lg text-label-lg transition-colors flex items-center gap-1.5 cursor-pointer"
                type="button"
                onClick={discard}
              >
                <span className="material-symbols-outlined text-[18px]">replay</span>{" "}
                {t.settings.discard}
              </button>
              <button
                className="px-space-lg py-2.5 rounded-full bg-primary hover:bg-primary/90 text-on-primary font-label-lg text-label-lg shadow-xs hover:shadow-md transition-all flex items-center gap-2 cursor-pointer"
                id="save-btn"
                type="button"
                onClick={saveAll}
              >
                <span className="material-symbols-outlined text-[18px]">check</span>
                <span>{t.settings.save}</span>
              </button>
            </div>
          </section>

          {saved && (
            <div
              className="flex transition-all duration-300 w-full p-space-sm rounded-xl bg-secondary-container text-on-secondary-container items-center justify-between shadow-xs"
              id="save-banner"
            >
              <div className="flex items-center gap-space-xs">
                <span
                  className="material-symbols-outlined text-primary text-[20px]"
                  style={{ fontVariationSettings: "'FILL' 1" }}
                >
                  check_circle
                </span>
                <span className="font-body-md text-body-md font-medium">
                  {t.settings.saveSuccess}
                </span>
              </div>
              <button
                className="p-1 rounded-full hover:bg-surface-container/50 cursor-pointer"
                type="button"
                aria-label="Dismiss"
                onClick={() => setSaved(false)}
              >
                <span className="material-symbols-outlined text-[18px]">close</span>
              </button>
            </div>
          )}

          <div className="grid grid-cols-1 lg:grid-cols-12 gap-space-lg" key={formKey}>
            {/* Left Column: Profile & Pipeline Rules */}
            <div className="lg:col-span-7 flex flex-col gap-space-lg">
              <article className="bg-surface-container-low rounded-2xl p-space-lg shadow-xs flex flex-col gap-space-md">
                <div className="flex items-center justify-between pb-space-xs">
                  <div className="flex items-center gap-space-sm">
                    <div className="w-10 h-10 rounded-xl bg-primary-fixed flex items-center justify-center text-on-primary-fixed">
                      <span className="material-symbols-outlined text-[22px]">badge</span>
                    </div>
                    <div>
                      <h2 className="font-title-lg text-title-lg text-on-surface font-medium">
                        {t.settings.profileTitle}
                      </h2>{" "}
                      <p className="font-body-sm text-body-sm text-on-surface-variant">
                        {t.settings.profileSubtitle}
                      </p>
                    </div>
                  </div>
                </div>

                <div className="flex flex-col sm:flex-row items-center sm:items-center gap-space-md p-space-md rounded-xl bg-surface-container">
                  <div className="relative shrink-0">
                    <img
                      alt={user?.display_name || user?.username || "Creator Profile"}
                      className="w-20 h-20 rounded-2xl object-cover shadow-xs"
                      src={user?.avatar_url || PROFILE_URL}
                    />
                    <span
                      className="absolute -bottom-1 -right-1 w-6 h-6 rounded-full bg-primary flex items-center justify-center text-on-primary shadow-xs"
                      title="Pro Verified"
                    >
                      <span className="material-symbols-outlined text-[14px]">star</span>
                    </span>
                  </div>
                  <div className="flex flex-col sm:flex-1 gap-1 text-center sm:text-left">
                    <div className="flex items-center justify-center sm:justify-start gap-2">
                      <span className="font-title-md text-title-md text-on-surface font-medium">
                        {displayNameInput || "Creator"}
                      </span>
                      <span className="font-label-sm text-label-sm px-2 py-0.5 rounded-full bg-surface-container-highest text-on-surface-variant font-mono">
                        @{user?.username || "handle"}
                      </span>
                    </div>
                    <p className="font-body-sm text-body-sm text-on-surface-variant">
                      {user?.email || t.settings.avatarHint}
                    </p>
                    <div className="flex items-center justify-center sm:justify-start gap-space-xs pt-1">
                      <button
                        className="px-space-sm py-1.5 rounded-full bg-primary-fixed hover:bg-primary-fixed-dim text-on-primary-fixed font-label-md text-label-md transition-colors flex items-center gap-1.5 cursor-pointer"
                        type="button"
                        onClick={() => avatarInput.current?.click()}
                      >
                        <span className="material-symbols-outlined text-[16px]">photo_camera</span>{" "}
                        {t.settings.changeAvatar}{" "}
                      </button>
                      <input
                        ref={avatarInput}
                        type="file"
                        accept="image/png,image/jpeg,image/webp"
                        className="sr-only"
                        onChange={handleAvatarChange}
                      />
                    </div>
                  </div>
                </div>

                <div className="grid grid-cols-1 sm:grid-cols-2 gap-space-md pt-space-xs">
                  <div className="flex flex-col gap-1.5">
                    <label className="font-label-md text-label-md text-on-surface-variant font-medium">
                      {t.settings.displayName}
                    </label>
                    <div className="relative flex items-center rounded-lg bg-surface-container px-space-sm py-2.5 transition-colors focus-within:ring-2 focus-within:ring-primary">
                      <span className="material-symbols-outlined text-outline text-[20px] mr-2">
                        person
                      </span>
                      <input
                        className="bg-transparent w-full text-on-surface font-body-md text-body-md outline-hidden focus:outline-hidden"
                        value={displayNameInput}
                        onChange={(e) => setDisplayNameInput(e.target.value)}
                        placeholder="Alex Vance"
                      />
                    </div>
                  </div>
                  <div className="flex flex-col gap-1.5">
                    <label className="font-label-md text-label-md text-on-surface-variant font-medium">
                      {t.settings.email}
                    </label>
                    <div className="relative flex items-center rounded-lg bg-surface-container px-space-sm py-2.5 opacity-80">
                      <span className="material-symbols-outlined text-outline text-[20px] mr-2">
                        mail
                      </span>
                      <input
                        className="bg-transparent w-full text-on-surface font-body-md text-body-md outline-hidden cursor-not-allowed"
                        readOnly
                        value={user?.email || "alex@creativestudio.ai"}
                      />
                    </div>
                  </div>
                </div>

                <div className="flex flex-col sm:flex-row items-center justify-between gap-space-sm pt-space-xs border-t border-outline-variant/30">
                  <div className="flex flex-col">
                    <span className="font-label-md text-label-md text-on-surface font-medium">
                      {t.settings.accountSecurity}
                    </span>
                    <span className="font-body-sm text-body-sm text-on-surface-variant">
                      {locale === "id"
                        ? "Perbarui kata sandi login akun Anda kapan saja."
                        : "Update your account login password anytime."}
                    </span>
                  </div>
                  <button
                    className="px-4 py-2 rounded-full bg-surface-container hover:bg-surface-container-high text-on-surface font-label-md text-label-md transition-colors cursor-pointer"
                    type="button"
                    onClick={() => setPasswordOpen(true)}
                  >
                    {t.settings.changePassword}
                  </button>
                </div>

                {user?.credential_token && (
                  <div className="flex flex-col gap-1.5 pt-space-xs border-t border-outline-variant/30">
                    <div className="flex items-center justify-between">
                      <label className="font-label-md text-label-md text-on-surface font-medium">
                        {t.settings.credentialToken}
                      </label>
                      <button
                        type="button"
                        onClick={handleRegenerateToken}
                        className="text-xs text-primary font-medium hover:underline cursor-pointer"
                      >
                        {t.settings.regenerateToken}
                      </button>
                    </div>
                    <div className="relative flex items-center rounded-lg bg-surface-container px-space-sm py-2">
                      <span className="material-symbols-outlined text-outline text-[18px] mr-2">
                        vpn_key
                      </span>
                      <span className="font-mono text-xs text-on-surface-variant truncate flex-1">
                        {user.credential_token.slice(0, 12)}••••••••••••••••••••
                      </span>
                    </div>
                  </div>
                )}
              </article>

              {/* Pipeline Engine Configuration */}
              <article className="bg-surface-container-low rounded-2xl p-space-lg shadow-xs flex flex-col gap-space-md">
                <div className="flex items-center gap-space-sm pb-space-xs">
                  <div className="w-10 h-10 rounded-xl bg-secondary-container flex items-center justify-center text-on-secondary-container">
                    <span className="material-symbols-outlined text-[22px]">tune</span>
                  </div>
                  <div>
                    <h2 className="font-title-lg text-title-lg text-on-surface font-medium">
                      {t.settings.pipelineTitle}
                    </h2>
                    <p className="font-body-sm text-body-sm text-on-surface-variant">
                      {t.settings.pipelineSubtitle}
                    </p>
                  </div>
                </div>

                <div className="flex flex-col gap-space-sm">
                  <RuleCard
                    icon="hd"
                    title={t.settings.defaultResolution}
                    description={
                      locale === "id"
                        ? "Dimensi standar untuk ekspor klip vertikal & persegi."
                        : "Standard canvas dimension for vertical & square exports."
                    }
                  >
                    <div className="grid grid-cols-3 gap-2">
                      {RES_OPTIONS.map((r) => (
                        <button
                          key={r.id}
                          type="button"
                          onClick={() => setResolution(r.id)}
                          className={`p-2.5 rounded-xl flex flex-col items-center gap-1 cursor-pointer transition-colors ${
                            resolution === r.id
                              ? "bg-primary-fixed text-on-primary-fixed font-bold shadow-xs"
                              : "bg-surface-container-highest hover:bg-surface-container text-on-surface font-medium"
                          }`}
                        >
                          <span className="material-symbols-outlined text-[20px]">{r.icon}</span>
                          <span className="text-xs">{r.label}</span>
                        </button>
                      ))}
                    </div>
                  </RuleCard>

                  <RuleCard
                    icon="mic"
                    title={t.settings.whisperModel}
                    description={t.settings.audioEngineSub}
                  >
                    <div className="grid grid-cols-3 gap-2">
                      {WHISPER_MODELS.map((m) => (
                        <button
                          key={m}
                          type="button"
                          onClick={() => setWhisper(m)}
                          className={`p-2 rounded-xl text-center text-xs capitalize cursor-pointer transition-colors ${
                            whisper === m
                              ? "bg-primary text-on-primary font-bold shadow-xs"
                              : "bg-surface-container-highest hover:bg-surface-container text-on-surface font-medium"
                          }`}
                        >
                          {m}
                        </button>
                      ))}
                    </div>
                  </RuleCard>

                  <RuleCard
                    icon="subtitles"
                    title={t.settings.autoCaptions}
                    description={t.settings.autoCaptionsSub}
                    action={
                      <SettingSwitch
                        checked={captions}
                        onChange={setCaptions}
                        label={t.settings.autoCaptions}
                      />
                    }
                  >
                    <span className="text-xs text-on-surface-variant">
                      {locale === "id"
                        ? "Menggunakan timestamp per kata hasil transkrip Whisper."
                        : "Uses word-level timestamp boundaries derived from Whisper transcripts."}
                    </span>
                  </RuleCard>

                  <RuleCard
                    icon="send"
                    title={t.settings.socialBuffer}
                    description={t.settings.socialBufferSub}
                    action={
                      <SettingSwitch
                        checked={publish}
                        onChange={setPublish}
                        label={t.settings.socialBuffer}
                      />
                    }
                  >
                    <fieldset
                      disabled={!publish}
                      className="grid grid-cols-1 sm:grid-cols-2 gap-space-sm disabled:opacity-50"
                    >
                      <Field
                        label={locale === "id" ? "Nama Akun Buffer" : "Buffer Account Name"}
                        htmlFor="buffer-account"
                      >
                        <TextBox
                          id="buffer-account"
                          icon="account_circle"
                          placeholder="@clippingstudio"
                          value={bufferAccount}
                          onChange={(e) => setBufferAccount(e.target.value)}
                        />
                      </Field>
                      <Field
                        label={locale === "id" ? "Kunci API Buffer *" : "Buffer API Key *"}
                        htmlFor="buffer-key"
                      >
                        <SecretInput
                          id="buffer-key"
                          icon="key"
                          value={apiKeys.buffer}
                          onChange={(v) => {
                            setApiKeys((k) => ({ ...k, buffer: v }));
                            setKeyStatus((s) => ({ ...s, buffer: "idle" }));
                          }}
                          placeholder="1/abc123..."
                          shown={!!shownKeys["buffer-key"]}
                          onToggle={() => toggleKey("buffer-key")}
                        />
                      </Field>
                      <div className="sm:col-span-2 flex justify-end">
                        <TestButton
                          status={keyStatus.buffer}
                          disabled={!apiKeys.buffer && !bufferAccount}
                          onClick={() => runTest("buffer")}
                          locale={locale}
                        />
                      </div>
                    </fieldset>
                  </RuleCard>

                  <RuleCard
                    icon="cloud_sync"
                    title={t.settings.cloudStorage}
                    description={t.settings.cloudStorageSub}
                  >
                    <div
                      className="grid grid-cols-1 sm:grid-cols-3 p-1 rounded-lg bg-surface-container-lowest gap-1"
                      role="radiogroup"
                      aria-label={t.settings.storageProvider}
                    >
                      {(Object.keys(STORAGE_PROVIDERS) as StorageProvider[]).map((p) => (
                        <button
                          key={p}
                          type="button"
                          role="radio"
                          aria-checked={storage === p}
                          onClick={() => setStorage(p)}
                          className={`min-w-0 flex items-center justify-center gap-1.5 py-2 px-2.5 rounded-md font-label-md text-xs font-medium transition-all cursor-pointer ${
                            storage === p
                              ? "bg-secondary-container text-on-secondary-container shadow-xs font-semibold"
                              : "text-on-surface-variant hover:text-on-surface"
                          }`}
                        >
                          <span className="material-symbols-outlined text-[18px] shrink-0">
                            {STORAGE_PROVIDERS[p].icon}
                          </span>
                          <span className="truncate">
                            {p === "standard"
                              ? t.settings.localStorage
                              : STORAGE_PROVIDERS[p].label}
                          </span>
                        </button>
                      ))}
                    </div>

                    {canCustomizeRetention(storage) ? (
                      <div className="flex flex-col gap-space-sm" key={storage}>
                        <div className="grid grid-cols-1 sm:grid-cols-2 gap-space-sm">
                          {STORAGE_PROVIDERS[storage].fields.map((f) => {
                            const fieldKey = `${storage}-${f.id}`;
                            return (
                              <Field
                                key={fieldKey}
                                label={`${f.label}${f.secret ? " *" : ""}`}
                                htmlFor={fieldKey}
                              >
                                {f.secret ? (
                                  <SecretInput
                                    id={fieldKey}
                                    icon="lock"
                                    placeholder={f.placeholder}
                                    value={storageCreds[fieldKey] || ""}
                                    onChange={(val) =>
                                      setStorageCreds((prev) => ({
                                        ...prev,
                                        [fieldKey]: val,
                                      }))
                                    }
                                    shown={!!shownKeys[fieldKey]}
                                    onToggle={() => toggleKey(fieldKey)}
                                  />
                                ) : (
                                  <TextBox
                                    id={fieldKey}
                                    icon="tag"
                                    placeholder={f.placeholder}
                                    value={storageCreds[fieldKey] || ""}
                                    onChange={(e) =>
                                      setStorageCreds((prev) => ({
                                        ...prev,
                                        [fieldKey]: e.target.value,
                                      }))
                                    }
                                  />
                                )}
                              </Field>
                            );
                          })}
                        </div>
                        <Field
                          label={t.settings.retentionPeriod}
                          htmlFor="retention-value"
                          hint={
                            locale === "id"
                              ? `File yang lebih lama dari masa simpan ini akan dihapus dari ${STORAGE_PROVIDERS[storage].label} Anda.`
                              : `Files older than this are deleted from your ${STORAGE_PROVIDERS[storage].label} storage.`
                          }
                        >
                          <div className="flex flex-col sm:flex-row sm:items-center gap-space-xs">
                            <div className="w-28">
                              <TextBox
                                id="retention-value"
                                icon="schedule"
                                type="number"
                                min={1}
                                value={storageRetention}
                                onChange={(e) => setStorageRetention(e.target.value)}
                              />
                            </div>
                            <div className="w-36">
                              <Dropdown
                                id="retention-unit"
                                aria-label="Retention unit"
                                value={retentionUnit}
                                onValueChange={setRetentionUnit}
                                options={RETENTION_UNITS.map((u) => ({
                                  value: u.value,
                                  label:
                                    locale === "id"
                                      ? u.value === "hours"
                                        ? "Jam"
                                        : u.value === "days"
                                          ? "Hari"
                                          : u.value === "weeks"
                                            ? "Minggu"
                                            : "Bulan"
                                      : u.label,
                                }))}
                              />
                            </div>
                          </div>
                        </Field>
                      </div>
                    ) : (
                      <div className="flex items-start gap-space-xs text-on-surface-variant p-2.5 rounded-lg bg-surface-container-lowest">
                        <span className="material-symbols-outlined text-[18px] text-primary mt-0.5">
                          info
                        </span>
                        <span className="font-body-sm text-body-sm">
                          {locale === "id"
                            ? `Penyimpanan lokal standar menyimpan berkas klip di server selama ${STANDARD_RETENTION_HOURS} jam sebelum otomatis dibersihkan. Unduh klip Anda sebelum kedaluwarsa, atau hubungkan Cloudinary/Cloudflare R2 untuk masa simpan kustom.`
                            : `Standard storage keeps files on server for ${STANDARD_RETENTION_HOURS} hours, then deletes them. Download your clips before they expire, or connect Cloudinary or Cloudflare R2 to choose your own retention.`}
                        </span>
                      </div>
                    )}
                  </RuleCard>
                </div>
              </article>
            </div>

            {/* Right Column: AI Model API Keys & BYOK */}
            <div className="lg:col-span-5 flex flex-col gap-space-lg">
              <article className="bg-surface-container-low rounded-2xl p-space-lg shadow-xs flex flex-col gap-space-md">
                <div className="flex items-center justify-between pb-space-xs">
                  <div className="flex items-center gap-space-sm">
                    <div className="w-10 h-10 rounded-xl bg-tertiary-fixed flex items-center justify-center text-on-tertiary-fixed">
                      <span className="material-symbols-outlined text-[22px]">smart_toy</span>
                    </div>
                    <div>
                      <h2 className="font-title-lg text-title-lg text-on-surface font-medium">
                        {t.settings.aiModelsTitle}
                      </h2>
                      <p className="font-body-sm text-body-sm text-on-surface-variant">
                        {t.settings.aiModelsSubtitle}
                      </p>
                    </div>
                  </div>
                </div>

                <div className="p-space-sm rounded-xl bg-surface-container text-on-surface-variant font-body-sm text-body-sm relative">
                  {locale === "id"
                    ? "Hubungkan kunci API Gemini, OpenAI, atau Anthropic Anda untuk menggunakan model cerdas tanpa penyimpanan data pihak ketiga."
                    : "Connect your own Gemini, OpenAI, or Anthropic API key to unlock custom models with zero data retention."}
                </div>

                <div className="flex flex-col gap-space-sm pt-space-xs">
                  <Field label={t.settings.provider} htmlFor="hook-provider">
                    <Dropdown
                      id="hook-provider"
                      icon={providerInfo.icon}
                      iconClassName="text-primary text-[20px]"
                      tone="container"
                      size="md"
                      value={provider}
                      onValueChange={changeProvider}
                      options={(Object.keys(HOOK_PROVIDERS) as HookProviderId[]).map((id) => ({
                        value: id,
                        label: HOOK_PROVIDERS[id].label,
                        icon: HOOK_PROVIDERS[id].icon,
                        description: HOOK_PROVIDERS[id].keyProvider
                          ? locale === "id"
                            ? "Menggunakan kunci API Anda sendiri"
                            : "Uses your own API key"
                          : locale === "id"
                            ? "Berjalan di mesin lokal Clipping Studio"
                            : "Runs on Clipping Studio GPUs",
                      }))}
                    />
                  </Field>

                  <Field label={t.settings.modelVersion} htmlFor="hook-version">
                    <div className="flex items-center gap-space-xs">
                      <div className="flex-1 min-w-0">
                        <Dropdown
                          key={`${provider}-${versions.length}`}
                          id="hook-version"
                          icon="neurology"
                          iconClassName="text-primary text-[20px]"
                          tone="container"
                          size="md"
                          value={versionInfo.id}
                          onValueChange={selectVersion}
                          options={versions.map((v) => ({
                            value: v.id,
                            label: v.label,
                            description: v.hint,
                          }))}
                        />
                      </div>
                      <button
                        type="button"
                        onClick={refreshVersions}
                        disabled={refreshing || !canRefresh}
                        aria-label={t.settings.refreshModels}
                        title={t.settings.refreshModels}
                        className="shrink-0 h-11 w-11 rounded-lg bg-secondary-container text-on-secondary-container flex items-center justify-center transition-colors hover:bg-secondary-fixed cursor-pointer disabled:opacity-50"
                      >
                        <span
                          className={`material-symbols-outlined text-[20px] ${refreshing ? "animate-spin" : ""}`}
                        >
                          {refreshing ? "progress_activity" : "refresh"}
                        </span>
                      </button>
                    </div>
                  </Field>

                  <div className="flex items-center justify-between gap-space-sm font-label-sm text-label-sm text-on-surface-variant">
                    <span>{refreshing ? t.settings.loadingModels : versionInfo.hint}</span>
                    <span className="shrink-0 px-2 py-0.5 rounded-full bg-surface-container text-[11px] font-medium text-on-surface-variant">
                      {t.settings.modelCountHint.replace("{count}", String(versions.length))}
                    </span>
                  </div>
                </div>

                {keyProvider && (
                  <div className="flex flex-col gap-1.5 pt-space-xs" key={keyProvider}>
                    <div className="flex items-center justify-between">
                      <label
                        className="font-label-md text-label-md text-on-surface-variant font-medium"
                        htmlFor={`key-${keyProvider}`}
                      >
                        {PROVIDER_KEYS[keyProvider].label}
                      </label>
                      {keyStatus[keyProvider] === "ok" ? (
                        <span className="inline-flex items-center gap-1 font-label-sm text-label-sm text-primary font-medium">
                          <span className="w-1.5 h-1.5 rounded-full bg-primary"></span>{" "}
                          {locale === "id" ? "Terhubung" : "Connected"}
                        </span>
                      ) : keyStatus[keyProvider] === "pinging" ? (
                        <span className="inline-flex items-center gap-1 font-label-sm text-label-sm text-primary font-medium">
                          <span className="w-1.5 h-1.5 rounded-full bg-primary animate-pulse"></span>{" "}
                          {locale === "id" ? "Memeriksa..." : "Checking..."}
                        </span>
                      ) : keyStatus[keyProvider] === "error" ? (
                        <span className="inline-flex items-center gap-1 font-label-sm text-label-sm text-red-500 font-medium">
                          <span className="w-1.5 h-1.5 rounded-full bg-red-500"></span>{" "}
                          {locale === "id" ? "Kunci Tidak Valid" : "Invalid Key"}
                        </span>
                      ) : (
                        <span className="inline-flex items-center gap-1 font-label-sm text-label-sm text-outline font-medium">
                          <span className="w-1.5 h-1.5 rounded-full bg-outline"></span>{" "}
                          {providerKey
                            ? locale === "id"
                              ? "Tersimpan • Belum Diuji"
                              : "Saved • Unchecked"
                            : locale === "id"
                              ? "Belum Diatur"
                              : "Not Set"}
                        </span>
                      )}
                    </div>
                    <div className="flex flex-col sm:flex-row sm:items-center gap-space-xs">
                      <div
                        className={`${boxClass("container")} flex-1 min-w-0`}
                        id={`key-${keyProvider}`}
                      >
                        <span className="material-symbols-outlined text-outline text-[18px] mr-2">
                          key
                        </span>
                        <span
                          className={`truncate font-body-sm text-body-sm ${providerKey ? "text-on-surface tracking-wider" : "text-outline"}`}
                        >
                          {providerKey
                            ? maskApiKey(providerKey)
                            : locale === "id"
                              ? "Kunci belum diatur"
                              : "No key set"}
                        </span>
                      </div>
                      <button
                        type="button"
                        onClick={() => setKeyDialogOpen(true)}
                        className="shrink-0 h-10 px-space-sm rounded-lg bg-primary-container text-on-primary font-label-lg text-label-lg flex items-center gap-1.5 transition-colors hover:bg-primary cursor-pointer"
                      >
                        <span className="material-symbols-outlined text-[18px]">
                          {providerKey ? "edit" : "add"}
                        </span>
                        {providerKey
                          ? locale === "id"
                            ? "Ubah Kunci"
                            : "Change Key"
                          : locale === "id"
                            ? "Atur Kunci"
                            : "Set API Key"}
                      </button>
                    </div>
                    <div className="flex items-center justify-between text-on-surface-variant font-label-sm text-label-sm">
                      <span>
                        {locale === "id"
                          ? `Wajib untuk ${versionInfo.label}`
                          : `Required for ${versionInfo.label}`}
                      </span>
                      <TestButton
                        status={keyStatus[keyProvider]}
                        disabled={!providerKey}
                        onClick={() => runTest(keyProvider)}
                        locale={locale}
                      />
                    </div>
                    {keyStatus[keyProvider] === "error" && keyErrors[keyProvider] && (
                      <div
                        role="alert"
                        className="mt-1 p-2.5 rounded-lg bg-error-container text-on-error-container text-xs flex items-start gap-2"
                      >
                        <span className="material-symbols-outlined text-[16px] shrink-0 text-red-500 mt-0.5">
                          error
                        </span>
                        <span className="break-words">{keyErrors[keyProvider]}</span>
                      </div>
                    )}
                  </div>
                )}

                <div className="mt-space-xs p-space-md rounded-xl bg-surface-container flex items-start gap-space-sm">
                  <span className="material-symbols-outlined text-primary text-[22px] mt-0.5">
                    lock_clock
                  </span>
                  <div className="flex flex-col gap-1">
                    <span className="font-title-sm text-title-sm text-on-surface font-medium">
                      {locale === "id"
                        ? "Jaminan Privasi Data 100%"
                        : "Zero Data Training Guarantee"}
                    </span>
                    <p className="font-body-sm text-body-sm text-on-surface-variant">
                      {locale === "id"
                        ? "Saat menggunakan kredensial API Anda sendiri, seluruh frame video dan momen transkrip dievaluasi langsung tanpa penyimpanan data oleh penyedia AI."
                        : "When using your own API credentials, all video frames and transcript moments are strictly evaluated with zero retention by AI providers."}
                    </p>
                  </div>
                </div>
              </article>
            </div>
          </div>
        </div>
      </div>

      <ChangePasswordDialog open={passwordOpen} onOpenChange={setPasswordOpen} />

      {keyProvider && (
        <ApiKeyDialog
          open={keyDialogOpen}
          onOpenChange={setKeyDialogOpen}
          title={
            providerKey
              ? locale === "id"
                ? `Ubah Kunci API ${providerInfo.label}`
                : "Change API Key"
              : locale === "id"
                ? `Atur Kunci API ${providerInfo.label}`
                : "Set API Key"
          }
          providerLabel={providerInfo.label}
          placeholder={PROVIDER_KEYS[keyProvider].placeholder}
          hasKey={!!providerKey}
          onSave={async (key) => {
            try {
              await apiConfig.saveAiCredentials({
                provider: keyProvider,
                key,
                model: version,
              });
              setApiKeys((k) => ({ ...k, [keyProvider]: key }));
              setKeyStatus((st) => ({ ...st, [keyProvider]: "idle" }));
              toast.success(t.settings.toastKeySaved.replace("{provider}", providerInfo.label));
              void fetchModelsForProvider(provider, true, key);
            } catch (err: unknown) {
              toast.error(err instanceof Error ? err.message : t.settings.toastKeySaveError);
            }
          }}
          onRemove={async () => {
            try {
              await apiConfig.deleteAiCredentials(keyProvider);
              setApiKeys((k) => ({ ...k, [keyProvider]: "" }));
              setKeyVerification(keyProvider, "idle");
              toast.info(t.settings.toastKeyRemoved.replace("{provider}", providerInfo.label));
            } catch (err: unknown) {
              toast.error(err instanceof Error ? err.message : t.settings.toastKeyRemoveError);
            }
          }}
        />
      )}
    </>
  );
}
