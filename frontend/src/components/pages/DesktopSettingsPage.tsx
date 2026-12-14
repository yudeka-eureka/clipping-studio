import { Fragment, useCallback, useEffect, useState } from "react";
import { toast } from "sonner";

import { Toggle } from "@/components/studio/Toggle";
import { apiConfig, type StudioConfig } from "@/lib/api";
import { useAuth } from "@/lib/auth-context";
import { copyText } from "@/lib/clipboard";
import {
  COOKIE_BROWSERS,
  MCP_AGENT,
  desktopApi,
  type AgentId,
  type AgentInfo,
  type AgentScan,
  type AgentStatus,
  type CheckStatus,
  type DesktopSettings,
  type DoctorReport,
  type McpTargetStatus,
} from "@/lib/desktop-api";
import { useI18n } from "@/lib/i18n";
import { languageLabel } from "@/lib/languages";
import { cn } from "@/lib/utils";
import { PublishingSettings } from "@/components/desktop/PublishingSettings";
import {
  BTN_PRIMARY,
  BTN_TONAL,
  INPUT,
  SELECT,
  errorText,
} from "@/components/desktop/settings-styles";
import { Section } from "@/components/desktop/settings-ui";

const STATUS_TONE: Record<AgentStatus, string> = {
  ready: "bg-primary-fixed text-on-primary-fixed",
  ready_gui: "bg-primary-fixed text-on-primary-fixed",
  needs_login: "bg-tertiary-fixed text-on-tertiary-fixed",
  gui_only: "bg-secondary-container text-on-secondary-container",
  not_installed: "bg-surface-container-highest text-on-surface-variant",
};

function AgentStatusPill({ status }: { status: AgentStatus }) {
  const { t } = useI18n();
  const label: Record<AgentStatus, string> = {
    ready: t.desktop.statusReady,
    ready_gui: t.desktop.statusReadyGui,
    needs_login: t.desktop.statusNeedsLogin,
    gui_only: t.desktop.statusGuiOnly,
    not_installed: t.desktop.statusNotInstalled,
  };
  return (
    <span
      data-testid="agent-status"
      className={cn("rounded-full px-2.5 py-0.5 text-label-sm font-medium", STATUS_TONE[status])}
    >
      {label[status]}
    </span>
  );
}

const KNOWN_AGENTS: readonly AgentId[] = ["agy", "claude", "codex", "gemini"];

/** "14 Des 2026 10.20" / "Dec 14, 2026, 10:20 AM" from unix seconds. */
function formatWhen(seconds: number, locale: string): string {
  return new Date(seconds * 1000).toLocaleString(locale === "id" ? "id-ID" : "en-US", {
    dateStyle: "medium",
    timeStyle: "short",
  });
}

/** The agent's next step in the UI language (the core's own text only for agents unknown here). */
function AgentHint({ agent }: { agent: AgentInfo }) {
  const { t } = useI18n();
  const className = "text-body-sm text-on-surface-variant";
  if (!KNOWN_AGENTS.includes(agent.id)) {
    return agent.hint ? <p className={className}>{agent.hint}</p> : null;
  }
  const template = {
    not_installed: t.desktop.agentHintInstall,
    needs_login: t.desktop.agentHintLogin,
    gui_only: t.desktop.agentHintGui,
    ready: null,
    ready_gui: null,
  }[agent.status];
  if (!template) return null;
  const name =
    agent.status === "not_installed" && agent.id === "claude"
      ? `${agent.label} (claude.com/claude-code)`
      : agent.label;
  const parts = template
    .split("{agent}")
    .join(name)
    .split("{app}")
    .join(agent.gui?.label ?? agent.label)
    .split("{cmd}");
  return (
    <p data-testid="agent-hint" className={className}>
      {parts.map((part, i) => (
        <Fragment key={i}>
          {i > 0 && (
            <code className="rounded bg-surface-container px-1 font-mono text-[12px] text-on-surface">
              {agent.id}
            </code>
          )}
          {part}
        </Fragment>
      ))}
    </p>
  );
}

function AgentRow({
  agent,
  isDefault,
  model,
  onMakeDefault,
  onModel,
}: {
  agent: AgentInfo;
  isDefault: boolean;
  model: string;
  onMakeDefault: () => void;
  onModel: (model: string) => void;
}) {
  const { t } = useI18n();
  const runnable = agent.cli_path !== null;
  const presetIds = agent.models.map((m) => m.id);
  const isCustom = model !== "" && !presetIds.includes(model);
  const [custom, setCustom] = useState(isCustom ? model : "");
  const [showCustom, setShowCustom] = useState(isCustom);

  return (
    <li
      data-testid={`agent-${agent.id}`}
      className={cn(
        "flex flex-col gap-space-sm rounded-xl bg-surface-container-lowest p-space-sm ring-1 sm:p-space-md",
        isDefault ? "ring-primary" : "ring-outline-variant/40",
      )}
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex min-w-0 flex-wrap items-center gap-2">
          <h3 className="font-title-sm text-title-sm font-medium text-on-surface">{agent.label}</h3>
          <AgentStatusPill status={agent.status} />
          {runnable && (
            <span className="rounded-full bg-surface-container-high px-2 py-0.5 text-label-sm text-on-surface-variant">
              {agent.supports_video ? t.desktop.video : t.desktop.transcriptOnly}
            </span>
          )}
          {!agent.verified && runnable && (
            <span
              title={t.desktop.unverifiedHint}
              className="rounded-full bg-surface-container-high px-2 py-0.5 text-label-sm text-on-surface-variant"
            >
              {t.desktop.unverified}
            </span>
          )}
        </div>
        {runnable &&
          (isDefault ? (
            <span className="inline-flex items-center gap-1 text-label-md font-medium text-primary">
              <span className="material-symbols-outlined text-[18px]" aria-hidden="true">
                check_circle
              </span>
              {t.desktop.isDefault}
            </span>
          ) : (
            <button type="button" className={BTN_TONAL} onClick={onMakeDefault}>
              {t.desktop.setDefault}
            </button>
          ))}
      </div>

      {(agent.version || agent.cli_path) && (
        <p className="break-all font-mono text-[12px] text-on-surface-variant">
          {agent.version && t.desktop.version.replace("{v}", agent.version)}
          {agent.version && agent.cli_path && " · "}
          {agent.cli_path}
        </p>
      )}
      <AgentHint agent={agent} />
      {!agent.verified && runnable && (
        <p className="text-body-sm text-on-surface-variant">{t.desktop.unverifiedHint}</p>
      )}

      {runnable && (
        <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
          <label className="flex flex-col gap-1 text-label-md text-on-surface-variant">
            {t.desktop.model}
            <select
              className={SELECT}
              value={showCustom ? "__custom" : model}
              onChange={(e) => {
                if (e.target.value === "__custom") {
                  setShowCustom(true);
                  return;
                }
                setShowCustom(false);
                onModel(e.target.value);
              }}
            >
              {agent.models.map((m) => (
                <option key={m.id || "default"} value={m.id}>
                  {m.label || m.id}
                </option>
              ))}
              <option value="__custom">{t.desktop.customModel}</option>
            </select>
          </label>
          {showCustom && (
            <label className="flex flex-col gap-1 text-label-md text-on-surface-variant">
              {t.desktop.customModel}
              <input
                className={INPUT}
                value={custom}
                maxLength={120}
                placeholder={t.desktop.customModelPlaceholder}
                onChange={(e) => setCustom(e.target.value)}
                onBlur={() => custom.trim() !== model && onModel(custom.trim())}
              />
            </label>
          )}
        </div>
      )}
    </li>
  );
}

type McpAction = "connect" | "disconnect" | "update";

function Spinner() {
  return (
    <span
      className="material-symbols-outlined text-[16px] motion-safe:animate-spin"
      aria-hidden="true"
    >
      progress_activity
    </span>
  );
}

function McpRow({
  target,
  busy,
  onAction,
}: {
  target: McpTargetStatus;
  busy: McpAction | null;
  onAction: (action: McpAction) => void;
}) {
  const { t, locale } = useI18n();
  let state: string;
  if (!target.registered) {
    state = target.detected ? t.desktop.statusGuiOnly : t.desktop.notDetected;
  } else if (target.stale) {
    state = t.desktop.mcpStale.split("{app}").join(target.label);
  } else if (target.last_seen) {
    state = t.desktop.mcpLastUsed.replace("{time}", formatWhen(target.last_seen, locale));
  } else {
    state = t.desktop.mcpNotUsed;
  }
  return (
    <li
      data-testid={`mcp-${target.target}`}
      className="flex flex-wrap items-center justify-between gap-2 rounded-xl bg-surface-container-lowest p-space-sm ring-1 ring-outline-variant/40"
    >
      <div className="min-w-0 flex-1">
        <p className="font-title-sm text-title-sm font-medium text-on-surface">{target.label}</p>
        <p
          data-testid="mcp-state"
          className={cn(
            "text-body-sm",
            target.stale ? "text-on-surface" : "text-on-surface-variant",
          )}
        >
          {state}
        </p>
      </div>
      <div className="flex items-center gap-2">
        {target.stale && (
          <button
            type="button"
            disabled={busy !== null}
            className={BTN_PRIMARY}
            onClick={() => onAction("update")}
          >
            {busy === "update" && <Spinner />}
            {t.desktop.mcpUpdate}
          </button>
        )}
        <button
          type="button"
          disabled={busy !== null}
          className={target.registered ? BTN_TONAL : BTN_PRIMARY}
          onClick={() => onAction(target.registered ? "disconnect" : "connect")}
        >
          {(busy === "connect" || busy === "disconnect") && <Spinner />}
          {target.registered ? t.desktop.disconnect : t.desktop.connect}
        </button>
      </div>
    </li>
  );
}

const CHECK_ICON: Record<CheckStatus, { icon: string; tone: string }> = {
  ok: { icon: "check_circle", tone: "text-primary" },
  warning: { icon: "warning", tone: "text-tertiary" },
  missing: { icon: "remove_circle", tone: "text-outline" },
  error: { icon: "error", tone: "text-error" },
};

function DoctorList({ report }: { report: DoctorReport }) {
  const { t } = useI18n();
  const statusLabel: Record<CheckStatus, string> = {
    ok: t.desktop.checkOk,
    warning: t.desktop.checkWarning,
    missing: t.desktop.checkMissing,
    error: t.desktop.checkError,
  };
  return (
    <div className="flex flex-col gap-space-sm">
      <ul className="flex flex-col divide-y divide-outline-variant/40 rounded-xl bg-surface-container-lowest ring-1 ring-outline-variant/40">
        {report.checks.map((c) => (
          <li key={c.id} data-testid={`check-${c.id}`} className="flex gap-space-sm p-space-sm">
            <span
              className={cn(
                "material-symbols-outlined mt-0.5 text-[20px]",
                CHECK_ICON[c.status].tone,
              )}
              aria-hidden="true"
            >
              {CHECK_ICON[c.status].icon}
            </span>
            <div className="min-w-0 flex-1">
              <p className="flex flex-wrap items-center gap-x-2 text-label-lg font-medium text-on-surface">
                {c.label}
                <span className="text-label-sm font-normal text-on-surface-variant">
                  {statusLabel[c.status]} · {c.required ? t.desktop.required : t.desktop.optional}
                </span>
              </p>
              {c.detail && (
                <p className="break-words text-body-sm text-on-surface-variant">{c.detail}</p>
              )}
              {c.hint && c.status !== "ok" && (
                <p className="text-body-sm text-on-surface">{c.hint}</p>
              )}
            </div>
          </li>
        ))}
      </ul>
      <dl className="grid grid-cols-1 gap-x-space-md gap-y-1 text-body-sm sm:grid-cols-[auto_1fr]">
        {report.disk && (
          <>
            <dt className="text-on-surface-variant">Disk</dt>
            <dd className="text-on-surface">
              {t.desktop.disk
                .replace("{free}", report.disk.free_gb.toFixed(1))
                .replace("{total}", report.disk.total_gb.toFixed(1))}
            </dd>
          </>
        )}
        <dt className="text-on-surface-variant">{t.desktop.secretBackend}</dt>
        <dd className="text-on-surface">
          {report.secret_backend === "os_keychain"
            ? t.desktop.secretKeychain
            : t.desktop.secretFile}
        </dd>
        <dt className="text-on-surface-variant">{t.desktop.dataDir}</dt>
        <dd className="break-all font-mono text-[12px] text-on-surface">{report.data_dir}</dd>
      </dl>
    </div>
  );
}

/** Settings for the Tauri app: installed agents, MCP, System Doctor, account, processing. */
export function DesktopSettingsPage() {
  const { t, locale } = useI18n();
  const { user, openAuthModal, logout } = useAuth();
  const [scan, setScan] = useState<AgentScan | null>(null);
  const [scanning, setScanning] = useState(false);
  const [settings, setSettings] = useState<DesktopSettings | null>(null);
  const [config, setConfig] = useState<StudioConfig | null>(null);
  const [doctor, setDoctor] = useState<DoctorReport | null>(null);
  const [checking, setChecking] = useState(false);
  const [mcpBusy, setMcpBusy] = useState<{ target: string; action: McpAction } | null>(null);

  const runScan = useCallback(
    async (refresh: boolean) => {
      setScanning(true);
      try {
        setScan(await desktopApi.listAgents(refresh));
      } catch (err) {
        toast.error(t.desktop.loadFailed.replace("{error}", errorText(err)));
      } finally {
        setScanning(false);
      }
    },
    [t],
  );

  const runDoctor = useCallback(async () => {
    setChecking(true);
    try {
      setDoctor(await desktopApi.doctor(locale));
    } catch (err) {
      toast.error(t.desktop.loadFailed.replace("{error}", errorText(err)));
    } finally {
      setChecking(false);
    }
  }, [t, locale]);

  useEffect(() => {
    void runScan(false);
    void runDoctor();
    desktopApi
      .getSettings()
      .then(setSettings)
      .catch(() => {});
    apiConfig
      .get()
      .then(setConfig)
      .catch(() => {});
  }, [runScan, runDoctor]);

  const save = async (patch: Partial<DesktopSettings>) => {
    const previous = settings;
    if (previous) setSettings({ ...previous, ...patch });
    try {
      setSettings(await desktopApi.updateSettings(patch));
      toast.success(t.desktop.saved, { id: "desktop-settings-saved" });
    } catch (err) {
      setSettings(previous);
      toast.error(errorText(err));
    }
  };

  const runMcp = async (target: McpTargetStatus, action: McpAction) => {
    setMcpBusy({ target: target.target, action });
    try {
      setScan(
        await (action === "disconnect"
          ? desktopApi.disconnectMcp(target.target)
          : desktopApi.connectMcp(target.target)),
      );
      const message = {
        connect: t.desktop.connectedToast,
        update: t.desktop.updatedToast,
        disconnect: t.desktop.disconnectedToast,
      }[action];
      toast.success(message.split("{app}").join(target.label));
    } catch (err) {
      toast.error(errorText(err));
    } finally {
      setMcpBusy(null);
    }
  };

  const agents = scan?.agents ?? [];
  const defaultAgent = settings?.default_agent ?? null;
  const scannedAt = scan ? formatWhen(scan.scanned_at, locale) : null;
  const mcpCommand = scan?.mcp_server?.display ?? null;
  const mcpClients = scan?.mcp_clients ?? [];

  const copyMcpCommand = async () => {
    if (!mcpCommand) return;
    try {
      await copyText(mcpCommand);
      toast.success(t.desktop.mcpCopied, { id: "mcp-command-copied" });
    } catch (err) {
      toast.error(errorText(err));
    }
  };

  return (
    <div className="mx-auto flex w-full max-w-5xl flex-col gap-space-lg px-4 py-space-md sm:px-space-lg sm:py-space-lg">
      <header>
        <h1 className="font-headline-lg text-headline-lg font-normal tracking-tight text-on-surface">
          {t.desktop.pageTitle}
        </h1>
        <p className="mt-1 text-body-md text-on-surface-variant">{t.desktop.pageSubtitle}</p>
      </header>

      <Section
        id="agents"
        icon="smart_toy"
        title={t.desktop.agentsTitle}
        description={t.desktop.agentsDesc}
        action={
          <div className="flex items-center gap-2">
            {scannedAt && !scanning && (
              <span className="text-label-sm text-on-surface-variant">
                {t.desktop.lastScan.replace("{time}", scannedAt)}
              </span>
            )}
            <button
              type="button"
              className={BTN_TONAL}
              disabled={scanning}
              onClick={() => void runScan(true)}
            >
              <span
                className={cn(
                  "material-symbols-outlined text-[16px]",
                  scanning && "motion-safe:animate-spin",
                )}
                aria-hidden="true"
              >
                {scanning ? "progress_activity" : "refresh"}
              </span>
              {scanning ? t.desktop.scanning : t.desktop.rescan}
            </button>
          </div>
        }
      >
        {agents.length === 0 && scanning ? (
          <div className="h-40 animate-pulse rounded-xl bg-surface-container" aria-busy="true" />
        ) : (
          <ul className="flex flex-col gap-space-sm">
            {agents.map((agent) => (
              <AgentRow
                key={agent.id}
                agent={agent}
                isDefault={defaultAgent === agent.id}
                model={settings?.agent_models[agent.id] ?? ""}
                onMakeDefault={() => void save({ default_agent: agent.id })}
                onModel={(model) =>
                  void save({
                    agent_models: { ...(settings?.agent_models ?? {}), [agent.id]: model },
                  })
                }
              />
            ))}
          </ul>
        )}
      </Section>

      <Section id="mcp" icon="hub" title={t.desktop.mcpTitle} description={t.desktop.mcpDesc}>
        <ul className="flex flex-col gap-space-sm">
          {(scan?.mcp_targets ?? []).map((target) => (
            <McpRow
              key={target.target}
              target={target}
              busy={mcpBusy?.target === target.target ? mcpBusy.action : null}
              onAction={(action) => void runMcp(target, action)}
            />
          ))}
        </ul>
        {mcpClients.length > 0 && (
          <div className="rounded-xl bg-surface-container-lowest p-space-sm ring-1 ring-outline-variant/40">
            <h3 className="text-label-lg font-medium text-on-surface">
              {t.desktop.mcpClientsTitle}
            </h3>
            <ul data-testid="mcp-clients" className="mt-1 flex flex-col gap-1">
              {mcpClients.map((client) => (
                <li
                  key={client.name}
                  className="flex flex-wrap items-baseline justify-between gap-x-space-sm text-body-sm"
                >
                  <span className="text-on-surface">
                    {client.label}
                    {client.version && (
                      <span className="text-on-surface-variant"> {client.version}</span>
                    )}
                  </span>
                  <span className="text-on-surface-variant">
                    {formatWhen(client.last_seen, locale)}
                  </span>
                </li>
              ))}
            </ul>
          </div>
        )}
        <label className="flex items-center justify-between gap-space-sm rounded-xl bg-surface-container-lowest p-space-sm ring-1 ring-outline-variant/40">
          <span className="text-body-md text-on-surface">
            {t.desktop.isDefault}: {t.desktop.mcpAgentOption}
          </span>
          <Toggle
            label={t.desktop.mcpAgentOption}
            checked={defaultAgent === MCP_AGENT}
            onChange={(on) => void save({ default_agent: on ? MCP_AGENT : null })}
          />
        </label>
        {mcpCommand && (
          <details className="rounded-xl bg-surface-container-lowest p-space-sm ring-1 ring-outline-variant/40">
            <summary className="cursor-pointer text-label-lg font-medium text-on-surface">
              {t.desktop.mcpManual}
            </summary>
            <div className="mt-2 flex items-start gap-2">
              <code
                data-testid="mcp-command"
                className="block min-w-0 flex-1 break-all rounded-lg bg-surface-container p-2 font-mono text-[12px] text-on-surface"
              >
                {mcpCommand}
              </code>
              <button type="button" className={BTN_TONAL} onClick={() => void copyMcpCommand()}>
                <span className="material-symbols-outlined text-[16px]" aria-hidden="true">
                  content_copy
                </span>
                {t.desktop.mcpCopy}
              </button>
            </div>
            {mcpCommand.includes("~") && (
              <p className="mt-1 text-body-sm text-on-surface-variant">{t.desktop.mcpManualHint}</p>
            )}
          </details>
        )}
      </Section>

      <Section
        id="doctor"
        icon="health_and_safety"
        title={t.desktop.doctorTitle}
        description={t.desktop.doctorDesc}
        action={
          <button
            type="button"
            className={BTN_TONAL}
            disabled={checking}
            onClick={() => void runDoctor()}
          >
            <span
              className={cn(
                "material-symbols-outlined text-[16px]",
                checking && "motion-safe:animate-spin",
              )}
              aria-hidden="true"
            >
              {checking ? "progress_activity" : "refresh"}
            </span>
            {checking ? t.desktop.checking : t.desktop.runDoctor}
          </button>
        }
      >
        {doctor ? (
          <DoctorList report={doctor} />
        ) : (
          <div className="h-40 animate-pulse rounded-xl bg-surface-container" aria-busy="true" />
        )}
      </Section>

      <Section
        id="account"
        icon="account_circle"
        title={t.desktop.accountTitle}
        description={t.desktop.accountDesc}
      >
        <div className="flex flex-wrap items-center justify-between gap-2">
          <p className="text-body-md text-on-surface">
            {user
              ? t.desktop.signedInAs.replace("{name}", user.display_name || user.username)
              : t.desktop.notSignedIn}
          </p>
          {user ? (
            <button type="button" className={BTN_TONAL} onClick={() => void logout()}>
              {t.sidebar.signOut}
            </button>
          ) : (
            <button type="button" className={BTN_PRIMARY} onClick={() => openAuthModal("signin")}>
              {t.header.signIn}
            </button>
          )}
        </div>
      </Section>

      <PublishingSettings />

      {settings && (
        <Section id="processing" icon="tune" title={t.desktop.processingTitle}>
          <div className="grid grid-cols-1 gap-space-md sm:grid-cols-2">
            <label className="flex flex-col gap-1 text-label-md text-on-surface-variant sm:col-span-2">
              {t.desktop.analysisMode}
              <select
                className={SELECT}
                value={settings.analysis_mode}
                onChange={(e) =>
                  void save({ analysis_mode: e.target.value as DesktopSettings["analysis_mode"] })
                }
              >
                <option value="video">{t.desktop.analysisVideo}</option>
                <option value="keyframes">{t.desktop.analysisKeyframes}</option>
              </select>
            </label>
            <label className="flex flex-col gap-1 text-label-md text-on-surface-variant">
              {t.desktop.whisperModel}
              <select
                className={SELECT}
                value={settings.whisper_model}
                onChange={(e) => void save({ whisper_model: e.target.value })}
              >
                {(config?.whisper_models ?? [settings.whisper_model]).map((m) => {
                  const label =
                    t.desktop.whisperModelLabels[m] ?? config?.whisper_model_labels?.[m];
                  return (
                    <option key={m} value={m}>
                      {label ? `${m} · ${label}` : m}
                    </option>
                  );
                })}
              </select>
            </label>
            <label className="flex flex-col gap-1 text-label-md text-on-surface-variant">
              {t.desktop.whisperLanguage}
              <select
                className={SELECT}
                value={settings.whisper_language}
                onChange={(e) => void save({ whisper_language: e.target.value })}
              >
                {(config?.whisper_languages ?? [settings.whisper_language]).map((l) => (
                  <option key={l} value={l}>
                    {l === "auto"
                      ? t.desktop.languageAuto
                      : languageLabel(l, locale, config?.whisper_language_labels?.[l])}
                  </option>
                ))}
              </select>
            </label>
            <div className="flex flex-col gap-1">
              <label className="flex flex-col gap-1 text-label-md text-on-surface-variant">
                {t.desktop.subtitleLanguage}
                <select
                  className={SELECT}
                  aria-describedby="subtitle-language-hint"
                  value={settings.subtitle_language ?? ""}
                  onChange={(e) => void save({ subtitle_language: e.target.value })}
                >
                  <option value="">{t.desktop.subtitleLanguageSame}</option>
                  {(config?.subtitle_languages ?? []).map((l) => (
                    <option key={l} value={l}>
                      {languageLabel(l, locale, config?.whisper_language_labels?.[l])}
                    </option>
                  ))}
                </select>
              </label>
              <span id="subtitle-language-hint" className="text-body-sm text-on-surface-variant">
                {t.desktop.subtitleLanguageHint}
              </span>
            </div>
            <div className="flex flex-col gap-1 sm:col-span-2">
              <label className="flex flex-col gap-1 text-label-md text-on-surface-variant">
                {t.desktop.ytCookies}
                <select
                  className={SELECT}
                  aria-describedby="yt-cookies-hint"
                  value={settings.ytdlp_cookies_from_browser ?? ""}
                  onChange={(e) =>
                    void save({ ytdlp_cookies_from_browser: e.target.value || null })
                  }
                >
                  <option value="">{t.desktop.ytCookiesOff}</option>
                  {COOKIE_BROWSERS.map((b) => (
                    <option key={b} value={b}>
                      {b.charAt(0).toUpperCase() + b.slice(1)}
                    </option>
                  ))}
                </select>
              </label>
              <span id="yt-cookies-hint" className="text-body-sm text-on-surface-variant">
                {t.desktop.ytCookiesHint}
              </span>
            </div>
            <label className="flex flex-col gap-1 text-label-md text-on-surface-variant">
              {t.desktop.aiTimeout}
              <input
                className={INPUT}
                type="number"
                min={1}
                max={360}
                defaultValue={settings.ai_timeout_minutes}
                onBlur={(e) => {
                  const v = Number(e.target.value);
                  if (Number.isFinite(v) && v !== settings.ai_timeout_minutes)
                    void save({ ai_timeout_minutes: v });
                }}
              />
            </label>
            <div className="grid grid-cols-2 gap-2">
              <label className="flex flex-col gap-1 text-label-md text-on-surface-variant">
                {t.desktop.maxJobs}
                <select
                  className={SELECT}
                  value={settings.max_concurrent_jobs}
                  onChange={(e) => void save({ max_concurrent_jobs: Number(e.target.value) })}
                >
                  {[1, 2, 3, 4].map((n) => (
                    <option key={n} value={n}>
                      {n}
                    </option>
                  ))}
                </select>
              </label>
              <label className="flex flex-col gap-1 text-label-md text-on-surface-variant">
                {t.desktop.maxRenders}
                <select
                  className={SELECT}
                  value={settings.max_concurrent_renders}
                  onChange={(e) => void save({ max_concurrent_renders: Number(e.target.value) })}
                >
                  {[1, 2, 3, 4, 6, 8].map((n) => (
                    <option key={n} value={n}>
                      {n}
                    </option>
                  ))}
                </select>
              </label>
              <span className="col-span-2 text-body-sm text-on-surface-variant">
                {t.desktop.restartHint}
              </span>
            </div>
          </div>
        </Section>
      )}

      {settings && (
        <Section id="advanced" icon="settings" title={t.desktop.advancedTitle}>
          <div className="flex flex-col gap-space-sm">
            <div className="flex items-start justify-between gap-space-md">
              <div>
                <p className="text-label-lg font-medium text-on-surface">{t.desktop.promptPack}</p>
                <p className="max-w-2xl text-body-sm text-on-surface-variant">
                  {t.desktop.promptPackDesc}
                </p>
              </div>
              <Toggle
                label={t.desktop.promptPack}
                checked={settings.manual_prompt_pack}
                onChange={(on) => void save({ manual_prompt_pack: on })}
              />
            </div>
            <div className="flex items-start justify-between gap-space-md">
              <div>
                <p className="text-label-lg font-medium text-on-surface">{t.desktop.telemetry}</p>
                <p className="max-w-2xl text-body-sm text-on-surface-variant">
                  {t.desktop.telemetryDesc}
                </p>
              </div>
              <Toggle
                label={t.desktop.telemetry}
                checked={settings.telemetry_enabled}
                onChange={(on) => void save({ telemetry_enabled: on })}
              />
            </div>
          </div>
        </Section>
      )}
    </div>
  );
}
