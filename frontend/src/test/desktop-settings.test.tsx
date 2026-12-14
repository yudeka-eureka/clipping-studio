import type { ReactNode } from "react";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { DesktopSettingsPage } from "@/components/pages/DesktopSettingsPage";
import { UploadPage } from "@/components/pages/UploadPage";
import { setDesktopPaths } from "@/lib/desktop";
import type { AgentScan, DesktopSettings, DoctorReport, McpTargetStatus } from "@/lib/desktop-api";
import { I18nProvider } from "@/lib/i18n";

vi.mock("@tanstack/react-router", () => ({
  useNavigate: () => vi.fn(),
  createFileRoute: () => (opts: unknown) => opts,
  Link: ({ children, to, ...props }: { children?: ReactNode; to?: string }) => (
    <a href={to} {...props}>
      {children}
    </a>
  ),
}));

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invoke(...args),
  convertFileSrc: (p: string) => `asset://localhost/${p}`,
}));
vi.mock("@tauri-apps/api/webview", () => ({
  getCurrentWebview: () => ({ onDragDropEvent: async () => () => {} }),
}));

const mockUseAuth = vi.fn();
vi.mock("@/lib/auth-context", () => ({ useAuth: () => mockUseAuth() }));
const mockUseJobs = vi.fn();
vi.mock("@/lib/jobs-context", () => ({ useJobs: () => mockUseJobs() }));

const target = (
  t: "claude_desktop" | "codex" | "antigravity",
  label: string,
  registered = false,
  extra: Partial<McpTargetStatus> = {},
): McpTargetStatus => ({
  target: t,
  label,
  detected: t !== "codex",
  registered,
  stale: false,
  config_path: `/home/u/${t}.json`,
  last_seen: null,
  client: null,
  ...extra,
});

function scan(registered = false, mcp: Partial<AgentScan> = {}): AgentScan {
  return {
    agents: [
      {
        id: "agy",
        label: "Antigravity (agy)",
        status: "ready",
        cli_path: "/home/u/.local/bin/agy",
        version: "1.5.27",
        logged_in: true,
        supports_video: true,
        verified: true,
        models: [
          { id: "", label: "Bawaan agy" },
          { id: "gemini-4-hydrogen-low", label: "Gemini 4 Hydrogen (Low)" },
        ],
        features: [],
        gui: target("antigravity", "Antigravity"),
        hint: null,
      },
      {
        id: "claude",
        label: "Claude Code",
        status: "ready",
        cli_path: "/home/u/.local/bin/claude",
        version: "2.1.340",
        logged_in: true,
        supports_video: false,
        verified: true,
        models: [{ id: "", label: "Bawaan Claude Code" }],
        features: [],
        gui: target("claude_desktop", "Claude Desktop", registered),
        hint: null,
      },
      {
        id: "codex",
        label: "Codex",
        status: "needs_login",
        cli_path: "/usr/bin/codex",
        version: null,
        logged_in: false,
        supports_video: false,
        verified: false,
        models: [{ id: "", label: "Bawaan Codex" }],
        features: [],
        gui: target("codex", "Codex (Desktop/CLI)"),
        hint: "Codex terpasang tapi belum terlihat masuk.",
      },
      {
        id: "gemini",
        label: "Gemini CLI",
        status: "not_installed",
        cli_path: null,
        version: null,
        logged_in: false,
        supports_video: true,
        verified: false,
        models: [],
        features: [],
        gui: null,
        hint: "Pasang Gemini CLI.",
      },
    ],
    mcp_targets: [
      target("claude_desktop", "Claude Desktop", registered),
      target("codex", "Codex (Desktop/CLI)"),
      target("antigravity", "Antigravity"),
    ],
    mcp_server: {
      command: "/home/u/Apps/Clipping_Studio.AppImage",
      args: ["--mcp"],
      display: "~/Apps/Clipping_Studio.AppImage --mcp",
    },
    mcp_clients: [],
    scanned_at: 1_765_000_000,
    ...mcp,
  };
}

const SETTINGS: DesktopSettings = {
  default_agent: "agy",
  agent_models: {},
  analysis_mode: "video",
  whisper_model: "small",
  whisper_language: "auto",
  subtitle_language: "",
  max_concurrent_jobs: 1,
  max_concurrent_renders: 1,
  ai_timeout_minutes: 20,
  job_retention_hours: 0,
  manual_prompt_pack: false,
  telemetry_enabled: true,
  ytdlp_cookies_from_browser: null,
  last_agent_scan: null,
};

const DOCTOR: DoctorReport = {
  checks: [
    {
      id: "ffmpeg",
      label: "FFmpeg",
      status: "ok",
      detail: "ffmpeg 7.1",
      required: true,
      path: "/usr/bin/ffmpeg",
      version: "7.1",
      source: "system",
      hint: null,
    },
    {
      id: "facetrack",
      label: "Pelacak wajah (MediaPipe)",
      status: "missing",
      detail: "Tidak ditemukan",
      required: false,
      path: null,
      version: null,
      source: null,
      hint: "Pasang paket pelacak wajah.",
    },
  ],
  capabilities: { face_tracking: false, subtitles_supported: true, ffmpeg: true },
  disk: { total_gb: 500, free_gb: 123.4, status: "ok" },
  secret_backend: "encrypted_file",
  os: "linux",
  arch: "x86_64",
  data_dir: "/home/u/.local/share/com.clippingstudio.desktop",
  app_version: "0.1.0",
};

function core(overrides: Record<string, (args: Record<string, unknown>) => unknown> = {}) {
  let settings = { ...SETTINGS };
  invoke.mockImplementation(async (cmd: string, args: Record<string, unknown> = {}) => {
    if (overrides[cmd]) return overrides[cmd](args);
    switch (cmd) {
      case "list_agents":
        return scan();
      case "get_settings":
        return settings;
      case "update_settings":
        settings = { ...settings, ...(args["patch"] as Partial<DesktopSettings>) };
        return settings;
      case "doctor":
        return DOCTOR;
      case "get_studio_config":
        return {
          provider: "agy",
          providers: {},
          whisper_models: ["small", "medium"],
          whisper_model_labels: { small: "Cepat", medium: "Seimbang" },
          whisper_languages: ["auto", "id", "ja"],
          whisper_language_labels: { auto: "Otomatis", id: "Indonesia", ja: "Japanese" },
          subtitle_languages: ["id", "ja"],
          face_tracking: false,
          subtitles_supported: true,
          limits: { cooldown_seconds: 0 },
          paths: { data_dir: "/d", jobs_dir: "/d/jobs", branding_dir: "/d/b", sep: "/" },
        };
      case "buffer_accounts":
        return { accounts: [] };
      case "get_media_host":
        return {
          provider: "",
          cloudinary: { cloud_name: "", api_key: "", has_api_secret: false, configured: false },
          r2: {
            account_id: "",
            access_key_id: "",
            has_secret_access_key: false,
            bucket: "",
            public_url: "",
            configured: false,
          },
        };
      default:
        throw { kind: "not_found", status: 404, message: `unexpected ${cmd}` };
    }
  });
}

const wrap = (ui: ReactNode) => render(<I18nProvider>{ui}</I18nProvider>);

beforeEach(() => {
  vi.clearAllMocks();
  (window as unknown as Record<string, unknown>)["__TAURI_INTERNALS__"] = {};
  mockUseAuth.mockReturnValue({
    user: null,
    openAuthModal: vi.fn(),
    logout: vi.fn(),
    requireAuth: vi.fn(() => true),
  });
});

afterEach(() => {
  delete (window as unknown as Record<string, unknown>)["__TAURI_INTERNALS__"];
  setDesktopPaths(null);
});

describe("Desktop settings", () => {
  it("lists installed agents with readiness, tested state and the default", async () => {
    core();
    wrap(<DesktopSettingsPage />);
    const agy = await screen.findByTestId("agent-agy");
    expect(within(agy).getByTestId("agent-status")).toHaveTextContent(/Siap|Ready/);
    expect(within(agy).getByText(/Bawaan|Default/, { selector: "span" })).toBeInTheDocument();
    expect(within(agy).getByText(/1\.5\.27/)).toBeInTheDocument();

    const codex = screen.getByTestId("agent-codex");
    expect(within(codex).getByTestId("agent-status")).toHaveTextContent(
      /Perlu masuk|Needs sign-in/,
    );
    expect(within(codex).getAllByText(/Belum diuji|Not tested/).length).toBeGreaterThan(0);

    const gemini = screen.getByTestId("agent-gemini");
    expect(within(gemini).getByTestId("agent-status")).toHaveTextContent(
      /Belum terpasang|Not installed/,
    );
    expect(within(gemini).queryByRole("combobox")).toBeNull();
    expect(invoke).toHaveBeenCalledWith("list_agents", { refresh: false });
    // Next steps come from the UI's own words, with the command to run.
    expect(within(codex).getByTestId("agent-hint")).toHaveTextContent(
      "Codex sudah terpasang, tapi belum masuk. Jalankan codex di terminal, lalu masuk.",
    );
    expect(within(gemini).getByTestId("agent-hint")).toHaveTextContent(
      "Pasang Gemini CLI, lalu jalankan gemini sekali di terminal untuk masuk.",
    );
    expect(within(agy).queryByTestId("agent-hint")).toBeNull();
  });

  it("has no server address field: the account server is built in", async () => {
    core();
    wrap(<DesktopSettingsPage />);
    await screen.findByTestId("agent-agy");
    expect(document.getElementById("vps-url")).toBeNull();
    expect(screen.queryByText(/Alamat server|server address/i)).toBeNull();
    const update = invoke.mock.calls.find(([cmd]) => cmd === "update_settings");
    expect(update).toBeUndefined();
  });

  it("is all English when the app is in English", async () => {
    localStorage.setItem("clipping_studio_locale", "en");
    try {
      core();
      wrap(<DesktopSettingsPage />);
      const codex = await screen.findByTestId("agent-codex");
      await waitFor(() =>
        expect(within(codex).getByTestId("agent-hint")).toHaveTextContent(
          "Codex is installed but not signed in. Run codex in a terminal and sign in.",
        ),
      );
      const model = (await screen.findByLabelText("Transcription model")) as HTMLSelectElement;
      expect(Array.from(model.options).map((o) => o.textContent)).toEqual([
        "small · Fast, decent accuracy (~490 MB)",
        "medium · Balanced (~1.5 GB)",
      ]);
      const spoken = screen.getByLabelText("Video language") as HTMLSelectElement;
      expect(Array.from(spoken.options).map((o) => o.textContent)).toEqual([
        "Detect automatically",
        "Indonesian",
        "Japanese",
      ]);
      await waitFor(() => expect(invoke).toHaveBeenCalledWith("doctor", { lang: "en" }));
    } finally {
      localStorage.removeItem("clipping_studio_locale");
    }
  });

  it("names the AI apps that connected and updates an entry left by another copy", async () => {
    const connected = target("claude_desktop", "Claude Desktop", true, {
      last_seen: 1_765_000_000,
      client: "Claude Desktop",
    });
    const stale = target("codex", "Codex (Desktop/CLI)", true, { stale: true });
    const clients = [
      {
        name: "claude-ai",
        title: null,
        version: "0.14.2",
        last_seen: 1_765_000_000,
        target: "claude_desktop" as const,
        label: "Claude Desktop",
      },
      {
        name: "cursor-vscode",
        title: "Cursor",
        version: "1.2.0",
        last_seen: 1_764_000_000,
        target: null,
        label: "Cursor",
      },
    ];
    const report = scan(true, {
      mcp_targets: [connected, stale, target("antigravity", "Antigravity")],
      mcp_clients: clients,
    });
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, "clipboard", { value: { writeText }, configurable: true });
    core({ list_agents: () => report, connect_mcp: () => report });
    wrap(<DesktopSettingsPage />);

    const claude = await screen.findByTestId("mcp-claude_desktop");
    expect(within(claude).getByTestId("mcp-state")).toHaveTextContent(
      /Terhubung · terakhir dipakai/,
    );
    expect(within(claude).queryByRole("button", { name: "Perbarui" })).toBeNull();

    const codex = screen.getByTestId("mcp-codex");
    expect(within(codex).getByTestId("mcp-state")).toHaveTextContent(
      "Terhubung ke salinan lain Clipping Studio. Klik Perbarui agar Codex (Desktop/CLI) memakai aplikasi ini.",
    );
    await act(async () => {
      fireEvent.click(within(codex).getByRole("button", { name: "Perbarui" }));
    });
    expect(invoke).toHaveBeenCalledWith("connect_mcp", { target: "codex" });

    const list = screen.getByTestId("mcp-clients");
    expect(list).toHaveTextContent("Claude Desktop 0.14.2");
    expect(list).toHaveTextContent("Cursor 1.2.0");

    // The manual command shows the home folder as ~, never this machine's own path.
    const command = screen.getByTestId("mcp-command");
    expect(command).toHaveTextContent("~/Apps/Clipping_Studio.AppImage --mcp");
    expect(command.textContent).not.toContain("/home/u");
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: /Salin/ }));
    });
    expect(writeText).toHaveBeenCalledWith("~/Apps/Clipping_Studio.AppImage --mcp");
  });

  it("saves the default agent and model choices", async () => {
    core();
    wrap(<DesktopSettingsPage />);
    const claude = await screen.findByTestId("agent-claude");
    await act(async () => {
      fireEvent.click(within(claude).getByRole("button", { name: /Jadikan Bawaan|Make Default/ }));
    });
    expect(invoke).toHaveBeenCalledWith("update_settings", { patch: { default_agent: "claude" } });

    const agy = screen.getByTestId("agent-agy");
    await act(async () => {
      fireEvent.change(within(agy).getByRole("combobox"), {
        target: { value: "gemini-4-hydrogen-low" },
      });
    });
    expect(invoke).toHaveBeenCalledWith("update_settings", {
      patch: { agent_models: { agy: "gemini-4-hydrogen-low" } },
    });
  });

  it("connects a GUI app over MCP and rescans on demand", async () => {
    core({ connect_mcp: () => scan(true) });
    wrap(<DesktopSettingsPage />);
    const row = await screen.findByTestId("mcp-claude_desktop");
    await act(async () => {
      fireEvent.click(within(row).getByRole("button", { name: /Hubungkan|Connect/ }));
    });
    expect(invoke).toHaveBeenCalledWith("connect_mcp", { target: "claude_desktop" });
    await waitFor(() =>
      expect(
        within(screen.getByTestId("mcp-claude_desktop")).getByText(/Terhubung|Connected/),
      ).toBeInTheDocument(),
    );

    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: /Pindai Ulang|Scan Again/ }));
    });
    expect(invoke).toHaveBeenCalledWith("list_agents", { refresh: true });
  });

  it("shows System Doctor results and keeps the manual prompt pack off by default", async () => {
    core();
    wrap(<DesktopSettingsPage />);
    const face = await screen.findByTestId("check-facetrack");
    expect(face).toHaveTextContent("Pasang paket pelacak wajah.");
    expect(invoke).toHaveBeenCalledWith("doctor", { lang: "id" });
    expect(screen.getByText(/123\.4/)).toBeInTheDocument();
    expect(screen.getByText(/File terenkripsi|Encrypted file/)).toBeInTheDocument();

    const pack = await screen.findByRole("switch", {
      name: /ekspor prompt manual|manual prompt export/i,
    });
    expect(pack).toHaveAttribute("aria-checked", "false");
    await act(async () => {
      fireEvent.click(pack);
    });
    expect(invoke).toHaveBeenCalledWith("update_settings", { patch: { manual_prompt_pack: true } });
  });

  it("lets yt-dlp read YouTube cookies from a chosen browser", async () => {
    core();
    wrap(<DesktopSettingsPage />);
    const select = (await screen.findByLabelText("Cookies YouTube")) as HTMLSelectElement;
    expect(select.value).toBe("");
    await act(async () => {
      fireEvent.change(select, { target: { value: "firefox" } });
    });
    expect(invoke).toHaveBeenCalledWith("update_settings", {
      patch: { ytdlp_cookies_from_browser: "firefox" },
    });
    await act(async () => {
      fireEvent.change(select, { target: { value: "" } });
    });
    expect(invoke).toHaveBeenCalledWith("update_settings", {
      patch: { ytdlp_cookies_from_browser: null },
    });
  });

  it("picks the subtitle language, defaulting to the video's own", async () => {
    core();
    wrap(<DesktopSettingsPage />);
    const select = (await screen.findByLabelText("Bahasa subtitle")) as HTMLSelectElement;
    expect(select.value).toBe("");
    // Named in the UI language ("Jepang" in Indonesian), not the core's English label.
    expect(within(select).getByRole("option", { name: "Jepang" })).toBeTruthy();
    expect(select).toHaveAccessibleDescription(/agen AI baris demi baris/);
    await act(async () => {
      fireEvent.change(select, { target: { value: "ja" } });
    });
    expect(invoke).toHaveBeenCalledWith("update_settings", { patch: { subtitle_language: "ja" } });
    // Spoken languages offer auto-detect plus every language.
    const spoken = screen.getByLabelText("Bahasa video") as HTMLSelectElement;
    expect(Array.from(spoken.options).map((o) => o.value)).toEqual(["auto", "id", "ja"]);
    expect(Array.from(spoken.options).map((o) => o.textContent)).toEqual([
      "Deteksi otomatis",
      "Indonesia",
      "Jepang",
    ]);
  });

  it("rolls back and reports a failed save", async () => {
    core({
      update_settings: () => {
        throw { kind: "invalid", status: 400, message: "Pengaturan tidak valid" };
      },
    });
    wrap(<DesktopSettingsPage />);
    const pack = await screen.findByRole("switch", {
      name: /ekspor prompt manual|manual prompt export/i,
    });
    await act(async () => {
      fireEvent.click(pack);
    });
    await waitFor(() => expect(pack).toHaveAttribute("aria-checked", "false"));
  });
});

// The full Studio form takes ~2.5 s to render in jsdom; parallel runs can double that.
describe("Studio form on desktop", { timeout: 20_000 }, () => {
  it("lets the user pick an installed agent for the new project", async () => {
    core();
    const createJob = vi.fn().mockResolvedValue({ id: "new-job" });
    mockUseJobs.mockReturnValue({ createJob, setActiveJobId: vi.fn(), jobs: [] });
    wrap(<UploadPage />);

    const picker = (await screen.findByLabelText(/^(Agen AI|AI agent)$/)) as HTMLSelectElement;
    await waitFor(() => expect(picker.value).toBe("agy"));
    const labels = Array.from(picker.options).map((o) => o.textContent);
    expect(labels).toEqual([
      "Antigravity (agy)",
      "Claude Code",
      "Codex",
      expect.stringMatching(/MCP/),
    ]);
    fireEvent.change(picker, { target: { value: "claude" } });

    fireEvent.click(document.getElementById("tab-btn-url")!);
    fireEvent.change(screen.getByPlaceholderText(/youtube|youtu/i), {
      target: { value: "https://youtu.be/abc" },
    });
    await act(async () => {
      fireEvent.click(document.getElementById("start-ai-btn")!);
    });
    await waitFor(() => expect(createJob).toHaveBeenCalled());
    const input = createJob.mock.calls[0]![0];
    expect(input.url).toBe("https://youtu.be/abc");
    expect(input.options.agent).toBe("claude");
    expect(input.headers).toBeUndefined();
  });

  it("sets the project's video and subtitle language, starting from Settings", async () => {
    // Radix Select scrolls and captures pointers, which jsdom lacks.
    Element.prototype.scrollIntoView ??= () => {};
    Element.prototype.hasPointerCapture ??= () => false;
    Element.prototype.releasePointerCapture ??= () => {};
    core({
      get_studio_config: () => ({
        provider: "agy",
        providers: {},
        whisper_language: "ja",
        whisper_languages: ["auto", "id", "ja"],
        whisper_language_labels: { auto: "Otomatis", id: "Indonesia", ja: "Japanese" },
        subtitle_language: "id",
        subtitle_languages: ["id", "ja"],
        face_tracking: false,
        subtitles_supported: true,
        limits: { cooldown_seconds: 0 },
      }),
    });
    const createJob = vi.fn().mockResolvedValue({ id: "new-job" });
    mockUseJobs.mockReturnValue({ createJob, setActiveJobId: vi.fn(), jobs: [] });
    wrap(<UploadPage />);

    const spoken = await screen.findByLabelText(/^(Bahasa video|Video language)$/);
    const subs = screen.getByLabelText(/^(Bahasa subtitle|Subtitle language)$/);
    expect(spoken).toHaveTextContent(/(Jepang|Japanese)/);
    expect(subs).toHaveTextContent(/(Indonesia|Indonesian)/);
    // Translating subtitles explains who translates.
    expect(screen.getByText(/diterjemahkan agen AI|translated line by line/)).toBeInTheDocument();

    fireEvent.click(subs);
    fireEvent.click(await screen.findByRole("option", { name: /Sama dengan|Same as/ }));
    await waitFor(() => expect(subs).toHaveTextContent(/Sama dengan|Same as/));
    expect(screen.queryByText(/diterjemahkan agen AI|translated line by line/)).toBeNull();

    fireEvent.click(document.getElementById("tab-btn-url")!);
    fireEvent.change(screen.getByPlaceholderText(/youtube|youtu/i), {
      target: { value: "https://youtu.be/abc" },
    });
    await act(async () => {
      fireEvent.click(document.getElementById("start-ai-btn")!);
    });
    await waitFor(() => expect(createJob).toHaveBeenCalled());
    const options = createJob.mock.calls[0]![0].options;
    expect(options.language).toBe("ja");
    expect(options.subtitle_language).toBe("");
  });
});
