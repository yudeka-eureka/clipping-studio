/** Settings-page rules: hook provider/version and its API key, cloud storage, passwords. */

export type KeyProvider = "openai" | "gemini" | "anthropic";
export type HookProviderId = KeyProvider | "clipai";

export type ModelVersion = { id: string; label: string; hint: string };

const SELECTED_AI_STORAGE_KEY = "clipping_studio_ai_selection";

/**
 * Hook detection is chosen as provider + version. `versions` are curated offline defaults;
 * `remoteVersions` include additional versions revealed on check or live `/api/models`.
 */
export const HOOK_PROVIDERS: Record<
  HookProviderId,
  {
    label: string;
    icon: string;
    keyProvider: KeyProvider | null;
    versions: ModelVersion[];
    remoteVersions: ModelVersion[];
  }
> = {
  gemini: {
    label: "Google Gemini",
    icon: "auto_awesome",
    keyProvider: "gemini",
    versions: [
      {
        id: "gemini-3.8-flash",
        label: "Gemini 3.8 Flash",
        hint: "Default multimodal video analysis with fast hook & timestamp detection.",
      },
      {
        id: "gemini-3.7-flash",
        label: "Gemini 3.7 Flash",
        hint: "Fast multimodal video analysis with balanced cost.",
      },
      {
        id: "gemini-3.6-flash",
        label: "Gemini 3.6 Flash",
        hint: "Reliable multimodal processing for long-form sources.",
      },
      {
        id: "gemini-3.5-flash",
        label: "Gemini 3.5 Flash",
        hint: "High-accuracy multimodal analysis for complex video streams.",
      },
      {
        id: "gemini-3.5-flash-lite",
        label: "Gemini 3.5 Flash Lite",
        hint: "Ultra-low-cost multimodal extraction for rapid drafts.",
      },
      {
        id: "gemini-3.1-flash-lite",
        label: "Gemini 3.1 Flash Lite",
        hint: "Lightweight model for quick highlights.",
      },
      {
        id: "gemini-3.1-pro-preview",
        label: "Gemini 3.1 Pro Preview",
        hint: "Long-context reasoning and detailed narrative hook selection.",
      },
      {
        id: "gemini-1.5-pro",
        label: "Gemini 1.5 Pro",
        hint: "Legacy multimodal video analysis with precise cut timestamps.",
      },
      {
        id: "gemini-1.5-flash",
        label: "Gemini 1.5 Flash",
        hint: "Legacy fast model with lower token cost.",
      },
    ],
    remoteVersions: [
      {
        id: "gemini-2.5-pro",
        label: "Gemini 2.5 Pro",
        hint: "Multimodal pro model with extended video context.",
      },
      {
        id: "gemini-2.5-flash",
        label: "Gemini 2.5 Flash",
        hint: "Fast multimodal variant.",
      },
      {
        id: "gemini-2.5-flash-lite",
        label: "Gemini 2.5 Flash Lite",
        hint: "Lightweight multimodal variant.",
      },
    ],
  },
  openai: {
    label: "OpenAI",
    icon: "bolt",
    keyProvider: "openai",
    versions: [
      {
        id: "gpt-5.6-terra",
        label: "GPT-5.6 Terra",
        hint: "Default OpenAI model for balanced transcript & frame hook scoring.",
      },
      {
        id: "gpt-6-astra",
        label: "GPT-6 Astra",
        hint: "Highest reasoning capability for nuanced narrative hooks.",
      },
      {
        id: "gpt-5.6-sol",
        label: "GPT-5.6 Sol",
        hint: "High-precision frame and transcript hook synthesis.",
      },
      {
        id: "gpt-5.6-luna",
        label: "GPT-5.6 Luna",
        hint: "Fast, cost-effective OpenAI transcript extraction.",
      },
      {
        id: "gpt-5.5-pro",
        label: "GPT-5.5 Pro",
        hint: "Deep analysis for multi-speaker interviews and podcasts.",
      },
      {
        id: "gpt-5.5",
        label: "GPT-5.5",
        hint: "General-purpose vision + transcript reasoning.",
      },
      {
        id: "gpt-5.4-mini",
        label: "GPT-5.4 Mini",
        hint: "Balanced speed and token efficiency.",
      },
      {
        id: "gpt-5.4-nano",
        label: "GPT-5.4 Nano",
        hint: "Minimal latency and cost for short sources.",
      },
      {
        id: "gpt-5-mini",
        label: "GPT-5 Mini",
        hint: "Compact OpenAI model for quick drafts.",
      },
      {
        id: "gpt-5-nano",
        label: "GPT-5 Nano",
        hint: "Ultra-compact OpenAI tier.",
      },
      {
        id: "gpt-4o",
        label: "GPT-4o",
        hint: "Native vision, strong at visual hooks and reactions.",
      },
      { id: "gpt-4o-mini", label: "GPT-4o mini", hint: "Lower cost, good for short-form sources." },
    ],
    remoteVersions: [
      { id: "gpt-4.1", label: "GPT-4.1", hint: "Improved long-context transcript reasoning." },
    ],
  },
  anthropic: {
    label: "Anthropic",
    icon: "forum",
    keyProvider: "anthropic",
    versions: [
      {
        id: "claude-opus-5",
        label: "Claude Opus 5",
        hint: "Default Anthropic model for narrative arcs and deep punchlines.",
      },
      {
        id: "claude-fable-5-1",
        label: "Claude Fable 5.1",
        hint: "Flagship storytelling and persuasive hook synthesis.",
      },
      {
        id: "claude-fable-5",
        label: "Claude Fable 5",
        hint: "Strong multi-speaker conversation comprehension.",
      },
      {
        id: "claude-opus-4-8",
        label: "Claude Opus 4.8",
        hint: "Deep analytical hook selection.",
      },
      {
        id: "claude-opus-4-7",
        label: "Claude Opus 4.7",
        hint: "Reliable long-transcript reasoning.",
      },
      {
        id: "claude-opus-4-6",
        label: "Claude Opus 4.6",
        hint: "Structured story-driven extraction.",
      },
      {
        id: "claude-sonnet-5",
        label: "Claude Sonnet 5",
        hint: "Fast narrative scoring with balanced cost.",
      },
      {
        id: "claude-sonnet-4-6",
        label: "Claude Sonnet 4.6",
        hint: "Responsive podcast clip curation.",
      },
      {
        id: "claude-haiku-4-5",
        label: "Claude Haiku 4.5",
        hint: "High-speed transcript-only hook scoring.",
      },
      {
        id: "claude-3.5-sonnet",
        label: "Claude 3.5 Sonnet",
        hint: "Classic model for story-driven podcasts.",
      },
      { id: "claude-3-haiku", label: "Claude 3 Haiku", hint: "Fast legacy transcript scoring." },
    ],
    remoteVersions: [
      { id: "claude-sonnet-4", label: "Claude Sonnet 4", hint: "Narrative-flow model." },
    ],
  },
  clipai: {
    label: "Clipping Studio Local",
    icon: "memory",
    keyProvider: null,
    versions: [
      {
        id: "turbo-local-v2",
        label: "Turbo-Local v2",
        hint: "Runs locally on workstation GPUs without external AI calls.",
      },
    ],
    remoteVersions: [
      {
        id: "turbo-local-v3",
        label: "Turbo-Local v3 (Beta)",
        hint: "Beta on-device model with faster reframing.",
      },
    ],
  },
};

/** The only API key field shown is the one for the chosen provider; local mode needs none. */
export function keyProviderFor(provider: HookProviderId): KeyProvider | null {
  return HOOK_PROVIDERS[provider].keyProvider;
}

/** Checking available versions needs the provider's API key (local mode needs none). */
export function canRefreshVersions(provider: HookProviderId, apiKey: string): boolean {
  return keyProviderFor(provider) === null || apiKey.trim().length > 0;
}

/** Versions offered for a provider, including remote ones once they've been checked. */
export function versionsFor(provider: HookProviderId, refreshed: boolean): ModelVersion[] {
  const p = HOOK_PROVIDERS[provider];
  return refreshed ? [...p.remoteVersions, ...p.versions] : p.versions;
}

function formatModelLabel(id: string): string {
  return id
    .split("-")
    .map((part) => {
      if (part === "gpt") return "GPT";
      if (/^[0-9.]+$/.test(part)) return part;
      return part.charAt(0).toUpperCase() + part.slice(1);
    })
    .join(" ");
}

/**
 * Merges live API model IDs with known metadata (and ensures any selected custom ID remains selectable).
 * When `liveIds` has items, all live IDs are returned without truncation.
 */
export function mergeAvailableModels(
  provider: HookProviderId,
  liveIds: string[] | undefined,
  refreshed: boolean,
  selectedModelId?: string,
  liveHint = "Available model from provider API.",
): ModelVersion[] {
  const curated = [...HOOK_PROVIDERS[provider].versions, ...HOOK_PROVIDERS[provider].remoteVersions];
  const metaMap = new Map(curated.map((v) => [v.id, v]));

  const baseList: ModelVersion[] =
    liveIds && liveIds.length > 0
      ? Array.from(new Set(liveIds.filter(Boolean))).map((id) => {
          const known = metaMap.get(id);
          return known ?? { id, label: formatModelLabel(id), hint: liveHint };
        })
      : versionsFor(provider, refreshed);

  if (selectedModelId && !baseList.some((v) => v.id === selectedModelId)) {
    const known = metaMap.get(selectedModelId);
    return [known ?? { id: selectedModelId, label: formatModelLabel(selectedModelId), hint: liveHint }, ...baseList];
  }

  return baseList;
}

export function saveSelectedAiConfig(provider: string, model: string): void {
  if (typeof window === "undefined" || !window.localStorage) return;
  try {
    window.localStorage.setItem(SELECTED_AI_STORAGE_KEY, JSON.stringify({ provider, model }));
  } catch {
    // ignore storage errors
  }
}

export function loadSelectedAiConfig(): { provider: string; model: string } | null {
  if (typeof window === "undefined" || !window.localStorage) return null;
  try {
    const raw = window.localStorage.getItem(SELECTED_AI_STORAGE_KEY);
    if (!raw) return null;
    const parsed = JSON.parse(raw) as { provider?: unknown; model?: unknown };
    if (typeof parsed.provider === "string" && typeof parsed.model === "string") {
      return { provider: parsed.provider, model: parsed.model };
    }
  } catch {
    // ignore
  }
  return null;
}

export function buildSelectedAiHeaders(fallback?: {
  provider: string;
  model: string;
}): Record<string, string> {
  const cfg = loadSelectedAiConfig() ?? fallback;
  if (!cfg) return {};
  const headers: Record<string, string> = {};
  const kp = cfg.provider in HOOK_PROVIDERS ? keyProviderFor(cfg.provider as HookProviderId) : null;
  if (kp) {
    headers["X-AI-Provider"] = kp;
  }
  if (cfg.model) {
    headers["X-AI-Model"] = cfg.model;
  }
  return headers;
}

/** Saved keys are shown masked, keeping only the last 4 characters. */
export function maskApiKey(key: string): string {
  if (!key) return "";
  if (key.length <= 4) return "•".repeat(key.length);
  return `${"•".repeat(8)}${key.slice(-4)}`;
}

export const WHISPER_MODELS = ["small", "medium", "large"] as const;
export type WhisperModel = (typeof WHISPER_MODELS)[number];

export type StorageProvider = "standard" | "cloudinary" | "r2";

export type StorageField = { id: string; label: string; secret?: boolean; placeholder: string };

export const STORAGE_PROVIDERS: Record<
  StorageProvider,
  { label: string; icon: string; fields: StorageField[] }
> = {
  standard: { label: "Server Standard", icon: "cloud", fields: [] },
  cloudinary: {
    label: "Cloudinary",
    icon: "photo_library",
    fields: [
      { id: "cloud-name", label: "Cloud Name", secret: true, placeholder: "my-studio" },
      { id: "api-key", label: "API Key", secret: true, placeholder: "123456789012345" },
      { id: "api-secret", label: "API Secret", secret: true, placeholder: "••••••••••••••••" },
    ],
  },
  r2: {
    label: "Cloudflare R2",
    icon: "cloud_upload",
    fields: [
      { id: "account-id", label: "Account ID", secret: true, placeholder: "a1b2c3d4e5f6..." },
      { id: "bucket", label: "Bucket Name", secret: true, placeholder: "clipping-exports" },
      { id: "access-key-id", label: "Access Key ID", secret: true, placeholder: "AKIA..." },
      {
        id: "secret-access-key",
        label: "Secret Access Key",
        secret: true,
        placeholder: "••••••••••••••••",
      },
      { id: "public-url", label: "Public Bucket URL", placeholder: "https://pub-xxxx.r2.dev" },
    ],
  },
};

/** Standard storage keeps files for a fixed 4 hours. */
export const STANDARD_RETENTION_HOURS = 4;

/** Retention can only be customised on the user's own storage (Cloudinary or R2). */
export function canCustomizeRetention(provider: StorageProvider): boolean {
  return provider !== "standard";
}

/** Change-password rules: same strength rule as sign-up (8+ chars with a number and a symbol). */
export const PASSWORD_MIN_LENGTH = 8;

export type PasswordChange = { current: string; next: string; confirm: string };
export type PasswordErrors = Partial<Record<keyof PasswordChange, string>>;

export function validatePasswordChange({ current, next, confirm }: PasswordChange): PasswordErrors {
  const errors: PasswordErrors = {};
  if (!current) errors.current = "Enter your current password.";
  if (next.length < PASSWORD_MIN_LENGTH || !/\d/.test(next) || !/[^A-Za-z0-9]/.test(next)) {
    errors.next = `Use at least ${PASSWORD_MIN_LENGTH} characters with numbers & symbols.`;
  } else if (current && next === current) {
    errors.next = "New password must be different from your current one.";
  }
  if (confirm !== next || !confirm) errors.confirm = "Passwords don't match.";
  return errors;
}
