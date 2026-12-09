import { useCallback, useEffect, useState, type ReactNode } from "react";
import { toast } from "sonner";

import { Toggle } from "@/components/studio/Toggle";
import { apiConfig, type StudioConfig } from "@/lib/api";
import { useAuth } from "@/lib/auth-context";
import {
  COOKIE_BROWSERS,
  MCP_AGENT,
  desktopApi,
  type AgentInfo,
  type AgentScan,
  type AgentStatus,
  type CheckStatus,
  type DesktopSettings,
  type DoctorReport,
  type McpTargetStatus,
} from "@/lib/desktop-api";
import { useI18n } from "@/lib/i18n";
import { cn } from "@/lib/utils";

const SELECT =
  "h-10 w-full rounded-lg bg-surface-container-lowest px-3 text-body-md text-on-surface ring-1 ring-outline-variant focus:outline-none focus:ring-2 focus:ring-primary disabled:opacity-50";
const INPUT = SELECT;
const BTN_TONAL =
  "inline-flex items-center gap-1.5 rounded-full bg-surface-container-high px-3.5 py-1.5 text-label-md font-medium text-on-surface hover:bg-surface-container-highest disabled:opacity-50 cursor-pointer disabled:cursor-not-allowed";
const BTN_PRIMARY =
  "inline-flex items-center gap-1.5 rounded-full bg-primary px-3.5 py-1.5 text-label-md font-medium text-on-primary hover:bg-primary/90 disabled:opacity-50 cursor-pointer disabled:cursor-not-allowed";

function errorText(err: unknown) {
  return err instanceof Error ? err.message : String(err);
}

function Section({
  id,
  icon,
  title,
  description,
  action,
  children,
}: {
  id: string;
  icon: string;
  title: string;
  description?: string;
  action?: ReactNode;
  children: ReactNode;
}) {
  return (
    <section
      aria-labelledby={`${id}-title`}
      className="flex flex-col gap-space-md rounded-2xl bg-surface-container-low p-space-md shadow-xs sm:p-space-lg"
    >
      <div className="flex flex-wrap items-start justify-between gap-space-sm">
        <div className="flex min-w-0 items-start gap-space-sm">
          <div className="flex h-10 w-10 shrink-0 items-center justify-center rounded-xl bg-primary-fixed text-on-primary-fixed">
            <span className="material-symbols-outlined text-[22px]" aria-hidden="true">
              {icon}
            </span>
          </div>
          <div className="min-w-0">
            <h2
              id={`${id}-title`}
              className="font-title-lg text-title-lg font-medium text-on-surface"
            >
              {title}
            </h2>
            {description && (
              <p className="mt-0.5 max-w-2xl text-body-sm text-on-surface-variant">{description}</p>
            )}
          </div>
        </div>
        {action}
      </div>
      {children}
    </section>
  );
}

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
      {agent.hint && <p className="text-body-sm text-on-surface-variant">{agent.hint}</p>}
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

function McpRow({
  target,
  busy,
  onToggle,
}: {
  target: McpTargetStatus;
  busy: boolean;
  onToggle: (connect: boolean) => void;
}) {
  const { t } = useI18n();
  return (
    <li
      data-testid={`mcp-${target.target}`}
      className="flex flex-wrap items-center justify-between gap-2 rounded-xl bg-surface-container-lowest p-space-sm ring-1 ring-outline-variant/40"
    >
      <div className="min-w-0">
        <p className="font-title-sm text-title-sm font-medium text-on-surface">{target.label}</p>
        <p className="text-body-sm text-on-surface-variant">
          {target.registered
            ? t.desktop.connected
            : target.detected
              ? t.desktop.statusGuiOnly
              : t.desktop.notDetected}
        </p>
      </div>
      <button
        type="button"
        disabled={busy}
        className={target.registered ? BTN_TONAL : BTN_PRIMARY}
        onClick={() => onToggle(!target.registered)}
      >
        {busy && (
          <span
            className="material-symbols-outlined text-[16px] motion-safe:animate-spin"
            aria-hidden="true"
          >
            progress_activity
          </span>
        )}
        {target.registered ? t.desktop.disconnect : t.desktop.connect}
      </button>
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
  const [mcpBusy, setMcpBusy] = useState<string | null>(null);
  const [vpsUrl, setVpsUrl] = useState("");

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
      setDoctor(await desktopApi.doctor());
    } catch (err) {
      toast.error(t.desktop.loadFailed.replace("{error}", errorText(err)));
    } finally {
      setChecking(false);
    }
  }, [t]);

  useEffect(() => {
    void runScan(false);
    void runDoctor();
    desktopApi
      .getSettings()
      .then((s) => {
        setSettings(s);
        setVpsUrl(s.vps_url);
      })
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

  const toggleMcp = async (target: McpTargetStatus, connect: boolean) => {
    setMcpBusy(target.target);
    try {
      setScan(
        await (connect
          ? desktopApi.connectMcp(target.target)
          : desktopApi.disconnectMcp(target.target)),
      );
      toast.success(
        (connect ? t.desktop.connectedToast : t.desktop.disconnectedToast)
          .split("{app}")
          .join(target.label),
      );
    } catch (err) {
      toast.error(errorText(err));
    } finally {
      setMcpBusy(null);
    }
  };

  const agents = scan?.agents ?? [];
  const defaultAgent = settings?.default_agent ?? null;
  const scannedAt = scan
    ? new Date(scan.scanned_at * 1000).toLocaleString(locale === "id" ? "id-ID" : "en-US", {
        dateStyle: "medium",
        timeStyle: "short",
      })
    : null;
  const mcpCommand = scan?.mcp_server
    ? [scan.mcp_server.command, ...scan.mcp_server.args]
        .map((p) => (p.includes(" ") ? `"${p}"` : p))
        .join(" ")
    : null;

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
              busy={mcpBusy === target.target}
              onToggle={(connect) => void toggleMcp(target, connect)}
            />
          ))}
        </ul>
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
            <code className="mt-2 block break-all rounded-lg bg-surface-container p-2 font-mono text-[12px] text-on-surface">
              {mcpCommand}
            </code>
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
        <label className="flex flex-col gap-1 text-label-md text-on-surface-variant">
          {t.desktop.vpsUrl}
          <input
            id="vps-url"
            className={INPUT}
            type="url"
            inputMode="url"
            value={vpsUrl}
            placeholder="https://"
            onChange={(e) => setVpsUrl(e.target.value)}
            onBlur={() =>
              settings &&
              vpsUrl.trim() !== settings.vps_url &&
              void save({ vps_url: vpsUrl.trim() })
            }
          />
          <span className="text-body-sm">{t.desktop.vpsUrlHint}</span>
        </label>
      </Section>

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
                {(config?.whisper_models ?? [settings.whisper_model]).map((m) => (
                  <option key={m} value={m}>
                    {config?.whisper_model_labels?.[m]
                      ? `${m} · ${config.whisper_model_labels[m]}`
                      : m}
                  </option>
                ))}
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
                    {config?.whisper_language_labels?.[l] ?? l}
                  </option>
                ))}
              </select>
            </label>
            <label className="flex flex-col gap-1 text-label-md text-on-surface-variant sm:col-span-2">
              {t.desktop.ytCookies}
              <select
                className={SELECT}
                value={settings.ytdlp_cookies_from_browser ?? ""}
                onChange={(e) => void save({ ytdlp_cookies_from_browser: e.target.value || null })}
              >
                <option value="">{t.desktop.ytCookiesOff}</option>
                {COOKIE_BROWSERS.map((b) => (
                  <option key={b} value={b}>
                    {b.charAt(0).toUpperCase() + b.slice(1)}
                  </option>
                ))}
              </select>
              <span className="text-body-sm">{t.desktop.ytCookiesHint}</span>
            </label>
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
