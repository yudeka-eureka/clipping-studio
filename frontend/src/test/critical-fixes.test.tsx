import type { ReactNode } from "react";
import { render, screen, fireEvent, waitFor, act } from "@testing-library/react";
import { describe, it, expect, vi, beforeEach, afterEach } from "vitest";

import { AppShell } from "@/components/layout/AppShell";
import { ProjectClipsDetailPage } from "@/components/pages/ProjectClipsDetailPage";
import { LandingPage } from "@/components/pages/LandingPage";
import { SettingsPage } from "@/components/pages/SettingsPage";
import { UploadPage } from "@/components/pages/UploadPage";
import { Route as AppRoute } from "@/routes/app";
import { JobsProvider } from "@/lib/jobs-context";
import { I18nProvider } from "@/lib/i18n";
import { ApiError, apiConfig, apiJobs, type Job, type StudioConfig } from "@/lib/api";

const mockNavigate = vi.fn();

vi.mock("@tanstack/react-router", () => ({
  useNavigate: () => mockNavigate,
  createFileRoute: () => (opts: unknown) => opts,
  Outlet: () => <div data-testid="outlet" />,
  useRouterState: ({ select }: { select: (s: { location: { pathname: string } }) => unknown }) =>
    select({ location: { pathname: "/app/clips" } }),
  Link: ({
    children,
    to,
    activeOptions: _activeOptions,
    activeProps: _activeProps,
    inactiveProps: _inactiveProps,
    ...props
  }: Record<string, unknown> & { children?: ReactNode; to?: string }) => (
    <a href={typeof to === "string" ? to : "#"} {...props}>
      {children}
    </a>
  ),
}));

const mockUseAuth = vi.fn();
vi.mock("@/lib/auth-context", () => ({
  useAuth: () => mockUseAuth(),
}));

const mockUseJobs = vi.fn();
vi.mock("@/lib/jobs-context", async () => {
  const actual = await vi.importActual<typeof import("@/lib/jobs-context")>("@/lib/jobs-context");
  return {
    ...actual,
    useJobs: () => mockUseJobs(),
  };
});

function makeConfig(overrides: Partial<StudioConfig> = {}): StudioConfig {
  return {
    provider: "gemini",
    public_mode: true,
    providers: {
      gemini: {
        label: "Google Gemini",
        video: true,
        has_key: true,
        key_hint: "…fnIw",
        model: "gemini-3.8-flash",
        default_model: "gemini-3.8-flash",
      },
    },
    has_key: true,
    key_hint: "…fnIw",
    model: "gemini-3.8-flash",
    ffmpeg: true,
    subtitles_supported: true,
    face_tracking: false,
    whisper_model: "small",
    whisper_models: ["small", "medium"],
    whisper_language: "auto",
    whisper_languages: ["auto", "id", "en"],
    aspects: ["9:16", "1:1"],
    max_filesize_mb: 500,
    max_duration_minutes: 45,
    job_retention_hours: 4,
    limits: {
      cooldown_seconds: 15,
      jobs_per_window: 1,
      window_seconds: 15,
      max_concurrent_jobs: 1,
      max_concurrent_renders: 1,
      execution_timeout_minutes: 60,
    },
    ...overrides,
  };
}

describe("PR 1 critical fixes", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    window.localStorage.clear();
    if (typeof globalThis.ResizeObserver === "undefined") {
      vi.stubGlobal(
        "ResizeObserver",
        class {
          observe() {}
          unobserve() {}
          disconnect() {}
        },
      );
    }
    mockUseAuth.mockReturnValue({
      user: { id: 1, username: "creator", email: "c@example.com" },
      loading: false,
      isAuthenticated: true,
      isAuthModalOpen: false,
      authModalMode: "signin",
      openAuthModal: vi.fn(),
      closeAuthModal: vi.fn(),
      requireAuth: vi.fn(() => true),
      refreshUser: vi.fn(),
      updateDisplayName: vi.fn(),
      updatePhoto: vi.fn(),
    });
  });

  afterEach(() => {
    vi.useRealTimers();
    vi.restoreAllMocks();
  });

  it("stops retrying initial failed WebSocket connections after 3 attempts and fetches jobs once", async () => {
    vi.useFakeTimers();
    const listSpy = vi.spyOn(apiJobs, "list").mockResolvedValue([]);

    const wsInstances: Array<{ onclose?: () => void; close: () => void }> = [];
    class FakeWebSocket {
      static OPEN = 1;
      readyState = 0;
      onopen?: () => void;
      onclose?: () => void;
      onerror?: () => void;
      onmessage?: (e: MessageEvent) => void;
      constructor() {
        wsInstances.push(this);
      }
      send() {}
      close() {
        this.onclose?.();
      }
    }
    vi.stubGlobal("WebSocket", FakeWebSocket);

    render(
      <JobsProvider>
        <div>child</div>
      </JobsProvider>,
    );

    await act(async () => {
      await Promise.resolve();
    });
    expect(listSpy).toHaveBeenCalledTimes(1);
    expect(wsInstances).toHaveLength(1);

    // 1st failure -> reconnect after 3s
    act(() => wsInstances[0]!.onclose?.());
    await act(async () => {
      await vi.advanceTimersByTimeAsync(3100);
    });
    expect(wsInstances).toHaveLength(2);

    // 2nd failure -> reconnect after 6s
    act(() => wsInstances[1]!.onclose?.());
    await act(async () => {
      await vi.advanceTimersByTimeAsync(6100);
    });
    expect(wsInstances).toHaveLength(3);

    // 3rd failure -> switches to fallback polling, no 4th WS attempt
    act(() => wsInstances[2]!.onclose?.());
    await act(async () => {
      await vi.advanceTimersByTimeAsync(30000);
    });
    expect(wsInstances).toHaveLength(3);
  });

  it("shows Invalid Key status in SettingsPage when getModels rejects on load", async () => {
    vi.spyOn(apiConfig, "get").mockResolvedValue(makeConfig());
    vi.spyOn(apiConfig, "getMediaCredentials").mockResolvedValue({ host: "default", fields: {} });
    vi.spyOn(apiConfig, "getModels").mockRejectedValue(
      new ApiError(400, "Gemini API (400): API key not valid. Please pass a valid API key."),
    );

    render(
      <I18nProvider>
        <SettingsPage />
      </I18nProvider>,
    );

    await waitFor(() => {
      expect(screen.getByRole("alert")).toHaveTextContent("API key not valid");
    });
    expect(screen.queryByText(/Terhubung ✓|Connected ✓/)).not.toBeInTheDocument();
  });

  it("shows Failed status and recovery UI instead of Analyzing on a failed project page", async () => {
    const failedJob: Job = {
      id: "20261204-080058-b5950c",
      name: "Demo Video",
      source_type: "url",
      created_at: 1700000000,
      status: "error",
      stage: "Gagal",
      progress: 0,
      error: "Gemini API (400): API key not valid.",
      clips: [],
      logs: [{ t: 1700000001, line: "❌ Gemini API (400): API key not valid." }],
      options: { aspect: "9:16" },
    };

    const retryJobSpy = vi.fn().mockResolvedValue({ ...failedJob, status: "queued", error: null });
    mockUseJobs.mockReturnValue({
      jobs: [failedJob],
      loading: false,
      setActiveJobId: vi.fn(),
      retryJob: retryJobSpy,
      rerenderJob: vi.fn(),
      cancelJob: vi.fn(),
      updateClip: vi.fn(),
      publishClip: vi.fn(),
    });

    render(
      <I18nProvider>
        <ProjectClipsDetailPage jobId="20261204-080058-b5950c" />
      </I18nProvider>,
    );

    expect(screen.queryByText(/Menganalisis|Analyzing/)).not.toBeInTheDocument();
    expect(
      screen.getByText(/Pemrosesan Video Gagal|Video Processing Failed/, { selector: "h2" }),
    ).toBeInTheDocument();
    expect(screen.getAllByText(/Gemini API \(400\)/).length).toBeGreaterThan(0);

    const retryBtn = screen
      .getByText(/Coba Lagi dari Tahap Terakhir|Retry from Last Stage/i)
      .closest("button");
    expect(retryBtn).toBeTruthy();
    await act(async () => {
      fireEvent.click(retryBtn!);
    });
    expect(retryJobSpy).toHaveBeenCalledWith("20261204-080058-b5950c", expect.any(Object));
    expect(screen.getByText(/Pengaturan|Settings/).closest("button")).toBeInTheDocument();

    // Customizer fieldset should be disabled when no clip exists
    const rerenderBtn = screen.getByText(/Render Ulang|Rerender Clip/i).closest("button");
    expect(rerenderBtn).toBeDisabled();
  });

  it("validates URL client-side and enforces 15s cooldown on UploadPage", async () => {
    const getCfgSpy = vi.spyOn(apiConfig, "get").mockResolvedValue(makeConfig());
    const createJobSpy = vi.fn().mockResolvedValue({
      id: "job-123456",
      name: "https://youtube.com/watch?v=abc",
      source_type: "url",
      created_at: 1700000000,
      status: "queued",
      stage: "Menunggu",
      progress: 0,
      error: null,
      clips: [],
      logs: [],
      options: {},
    });
    mockUseJobs.mockReturnValue({
      createJob: createJobSpy,
      setActiveJobId: vi.fn(),
    });

    const { unmount } = render(
      <I18nProvider>
        <UploadPage />
      </I18nProvider>,
    );
    await waitFor(() => expect(getCfgSpy).toHaveBeenCalledTimes(1));
    const toolbar = screen.getByTestId("upload-bottom-toolbar");
    expect(toolbar.className).toContain("fixed");
    expect(toolbar.className).toContain("bottom-0");

    // Switch to URL tab and submit invalid URL
    fireEvent.click(document.getElementById("tab-btn-url")!);
    const input = screen.getByPlaceholderText(/YouTube/i);
    fireEvent.change(input, { target: { value: "not-a-valid-url" } });
    fireEvent.click(document.getElementById("start-ai-btn")!);

    expect(createJobSpy).not.toHaveBeenCalled();
    expect(screen.getByRole("alert")).toBeInTheDocument();

    // Submit valid URL -> succeeds and persists 15s cooldown
    fireEvent.change(input, { target: { value: "https://youtube.com/watch?v=valid123" } });
    await act(async () => {
      fireEvent.click(document.getElementById("start-ai-btn")!);
    });

    expect(createJobSpy).toHaveBeenCalledTimes(1);
    expect(document.getElementById("start-ai-btn")).toBeDisabled();

    // Returning to UploadPage within 15s keeps submission disabled with countdown
    unmount();
    render(
      <I18nProvider>
        <UploadPage />
      </I18nProvider>,
    );
    await waitFor(() => expect(getCfgSpy).toHaveBeenCalledTimes(2));
    expect(document.getElementById("start-ai-btn")).toBeDisabled();
    expect(document.getElementById("start-ai-btn")?.textContent).toMatch(
      /Tunggu \d+ dtk|Wait \d+s/,
    );
  });

  it("lets guests browse /app without an auth wall or an auto-opened modal", async () => {
    const openAuthModal = vi.fn();
    mockUseAuth.mockReturnValue({
      user: null,
      loading: false,
      isAuthenticated: false,
      isAuthModalOpen: false,
      authModalMode: "signin",
      openAuthModal,
      closeAuthModal: vi.fn(),
      requireAuth: vi.fn(() => false),
    });
    mockUseJobs.mockReturnValue({ jobs: [], setActiveJobId: vi.fn() });
    vi.spyOn(apiJobs, "list").mockResolvedValue([]);
    vi.stubGlobal(
      "WebSocket",
      class {
        static OPEN = 1;
        close() {}
        send() {}
      },
    );

    const AppLayout = (AppRoute as unknown as { component: () => ReactNode }).component;
    render(
      <I18nProvider>
        <AppLayout />
      </I18nProvider>,
    );
    await act(async () => {
      await Promise.resolve();
    });

    expect(screen.getByTestId("outlet")).toBeInTheDocument();
    expect(screen.queryByText("Autentikasi Diperlukan")).not.toBeInTheDocument();
    expect(openAuthModal).not.toHaveBeenCalled();

    // The header offers sign-in instead of blocking the workspace.
    fireEvent.click(screen.getAllByRole("button", { name: /^(Masuk|Sign In)$/ })[0]!);
    expect(openAuthModal).toHaveBeenCalledWith("signin");
  });

  it("toggles mobile burger sidebar drawer open and closes on Escape", () => {
    mockUseJobs.mockReturnValue({ jobs: [], setActiveJobId: vi.fn() });

    render(
      <I18nProvider>
        <AppShell>
          <div>Workspace Content</div>
        </AppShell>
      </I18nProvider>,
    );

    const aside = document.getElementById("studio-sidebar")!;
    const openBtn = screen.getByLabelText(/Buka menu navigasi|Open navigation menu/);
    expect(openBtn).toHaveAttribute("aria-expanded", "false");
    expect(aside.className).toContain("-translate-x-full");

    fireEvent.click(openBtn);
    expect(openBtn).toHaveAttribute("aria-expanded", "true");
    expect(aside.className).toContain("translate-x-0");

    fireEvent.keyDown(window, { key: "Escape" });
    expect(openBtn).toHaveAttribute("aria-expanded", "false");
    expect(aside.className).toContain("-translate-x-full");
  });

  it("switches landing hero preview imagery consistently when toggling language", () => {
    render(
      <I18nProvider>
        <LandingPage />
      </I18nProvider>,
    );

    const desktopImg = screen.getByAltText(
      /Workspace Clipping Studio|Clipping Studio workspace/i,
    ) as HTMLImageElement;
    expect(desktopImg.getAttribute("src")).toBe("/landing/workspace-desktop.png");

    const toggleBtn = screen.getByTitle(/Switch to English|Ganti ke Bahasa Indonesia/i);
    fireEvent.click(toggleBtn);
    expect(desktopImg.getAttribute("src")).toBe("/landing/workspace-desktop-en.png");
  });
});
