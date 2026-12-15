import type { ReactNode } from "react";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { ProjectClipsDetailPage } from "@/components/pages/ProjectClipsDetailPage";
import { ProjectsGalleryPage } from "@/components/pages/ProjectsGalleryPage";
import { UploadPage } from "@/components/pages/UploadPage";
import { apiConfig, apiJobs, getMediaUrl, type Job, type StudioConfig } from "@/lib/api";
import { setDesktopPaths } from "@/lib/desktop";
import { I18nProvider } from "@/lib/i18n";

const mockNavigate = vi.fn();
vi.mock("@tanstack/react-router", () => ({
  useNavigate: () => mockNavigate,
  createFileRoute: () => (opts: unknown) => opts,
  Link: ({
    children,
    to,
    params,
    activeProps: _activeProps,
    activeOptions: _activeOptions,
    ...props
  }: Record<string, unknown> & { children?: ReactNode; to?: string; params?: { id?: string } }) => (
    <a href={typeof to === "string" ? to.replace("$id", params?.id ?? "") : "#"} {...props}>
      {children}
    </a>
  ),
}));

const mockInvoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => mockInvoke(...args),
  convertFileSrc: (path: string) => `asset://localhost/${encodeURIComponent(path)}`,
}));

const mockUseAuth = vi.fn();
vi.mock("@/lib/auth-context", () => ({ useAuth: () => mockUseAuth() }));

const mockUseJobs = vi.fn();
vi.mock("@/lib/jobs-context", () => ({ useJobs: () => mockUseJobs() }));

const now = Date.now() / 1000;

function makeJob(overrides: Partial<Job> & { id: string }): Job {
  return {
    name: overrides.id,
    source_type: "upload",
    created_at: now,
    status: "done",
    stage: "",
    progress: 1,
    error: null,
    clips: [],
    logs: [],
    options: { aspect: "9:16" },
    ...overrides,
  } as Job;
}

function config(overrides: Partial<StudioConfig> = {}): StudioConfig {
  return {
    provider: "gemini",
    public_mode: false,
    providers: {},
    has_key: true,
    key_hint: "",
    model: "gemini-3.8-flash",
    ffmpeg: true,
    subtitles_supported: true,
    face_tracking: true,
    whisper_model: "small",
    whisper_models: ["small"],
    whisper_language: "auto",
    whisper_languages: ["auto"],
    aspects: ["9:16"],
    max_filesize_mb: 500,
    max_duration_minutes: 45,
    job_retention_hours: 4,
    limits: {
      cooldown_seconds: 0,
      jobs_per_window: 1,
      window_seconds: 15,
      max_concurrent_jobs: 1,
      max_concurrent_renders: 1,
      execution_timeout_minutes: 60,
    },
    ...overrides,
  };
}

function jobsContext(overrides: Record<string, unknown> = {}) {
  return {
    jobs: [],
    loading: false,
    localPins: new Set<string>(),
    createJob: vi.fn(),
    retryJob: vi.fn(),
    deleteJob: vi.fn(),
    setPinned: vi.fn(),
    cancelJob: vi.fn(),
    rerenderJob: vi.fn(),
    publishClip: vi.fn(),
    setActiveJobId: vi.fn(),
    ...overrides,
  };
}

function signedIn(overrides: Record<string, unknown> = {}) {
  return {
    user: { id: 1, username: "creator", email: "c@example.com" },
    loading: false,
    openAuthModal: vi.fn(),
    requireAuth: vi.fn(() => true),
    ...overrides,
  };
}

const wrap = (ui: ReactNode) => render(<I18nProvider>{ui}</I18nProvider>);

beforeEach(() => {
  vi.clearAllMocks();
  window.localStorage.clear();
  vi.spyOn(apiConfig, "get").mockResolvedValue(config());
  mockUseAuth.mockReturnValue(signedIn());
});

afterEach(() => {
  vi.restoreAllMocks();
  delete (window as unknown as Record<string, unknown>)["__TAURI_INTERNALS__"];
  setDesktopPaths(null);
});

describe("Projects gallery (/app/clips)", () => {
  it("shows skeleton cards while the first load is running", () => {
    mockUseJobs.mockReturnValue(jobsContext({ loading: true }));
    wrap(<ProjectsGalleryPage />);
    expect(screen.getByLabelText(/Memuat proyek|Loading projects/).getAttribute("aria-busy")).toBe(
      "true",
    );
    expect(screen.queryAllByTestId("project-card")).toHaveLength(0);
  });

  it("teaches the workflow when there are no projects", () => {
    mockUseJobs.mockReturnValue(jobsContext());
    wrap(<ProjectsGalleryPage />);
    expect(
      screen.getByText(/Belum ada proyek|No projects yet/, { selector: "h3" }),
    ).toBeInTheDocument();
    expect(screen.getByText(/Cek Agen AI|Check AI Agents/).closest("a")).toHaveAttribute(
      "href",
      "/app/settings",
    );
  });

  it("renders cards with duration, clip count, top score and a live progress border", () => {
    mockUseJobs.mockReturnValue(
      jobsContext({
        jobs: [
          makeJob({
            id: "ready-job",
            name: "Founders scale AI",
            meta: { duration: 2538 },
            clips: [
              { id: "c1", score: 94, status: "ready" },
              { id: "c2", score: 70, status: "ready" },
            ] as Job["clips"],
          }),
          makeJob({ id: "busy-job", name: "Live render", status: "rendering", progress: 0.42 }),
        ],
      }),
    );
    wrap(<ProjectsGalleryPage />);
    const cards = screen.getAllByTestId("project-card");
    expect(cards).toHaveLength(2);
    const ready = cards.find((c) => within(c).queryByText("Founders scale AI"))!;
    expect(within(ready).getByText("42:18")).toBeInTheDocument();
    expect(within(ready).getByText(/2 klip|2 clips/)).toBeInTheDocument();
    expect(within(ready).getByText("Top 94")).toBeInTheDocument();
    expect(within(ready).getByText("Founders scale AI").closest("a")).toHaveAttribute(
      "href",
      "/app/clips/ready-job",
    );
    expect(within(ready).queryByTestId("progress-border")).toBeNull();

    const busy = cards.find((c) => within(c).queryByText("Live render"))!;
    expect(within(busy).getByText(/42%/)).toBeInTheDocument();
    const border = within(busy).getByTestId("progress-border");
    expect(border.querySelectorAll("rect")[1]?.getAttribute("stroke-dashoffset")).toBe("58");
  });

  it("searches across clip text and offers to clear filters when nothing matches", () => {
    mockUseJobs.mockReturnValue(
      jobsContext({
        jobs: [
          makeJob({
            id: "a",
            name: "Podcast",
            clips: [{ id: "c", title: "Pricing secrets", score: 80 }] as Job["clips"],
          }),
          makeJob({ id: "b", name: "Webinar" }),
        ],
      }),
    );
    wrap(<ProjectsGalleryPage />);
    const search = screen.getByLabelText(/Cari proyek|Search projects/);

    fireEvent.change(search, { target: { value: "pricing" } });
    expect(screen.getAllByTestId("project-card")).toHaveLength(1);

    fireEvent.change(search, { target: { value: "nothing-here" } });
    expect(screen.getByText(/nothing-here/)).toBeInTheDocument();
    fireEvent.click(screen.getAllByRole("button", { name: /Hapus Filter|Clear Filters/ })[0]!);
    expect(screen.getAllByTestId("project-card")).toHaveLength(2);
  });

  it("focuses search with Ctrl/Cmd+K", () => {
    mockUseJobs.mockReturnValue(jobsContext({ jobs: [makeJob({ id: "a" })] }));
    wrap(<ProjectsGalleryPage />);
    fireEvent.keyDown(window, { key: "k", ctrlKey: true });
    expect(document.activeElement).toBe(screen.getByLabelText(/Cari proyek|Search projects/));
  });

  it("asks guests to sign in before Process and keeps the form intact", async () => {
    const createJob = vi.fn();
    const requireAuth = vi.fn(() => false);
    mockUseAuth.mockReturnValue(signedIn({ user: null, requireAuth }));
    mockUseJobs.mockReturnValue(jobsContext({ createJob }));
    wrap(<ProjectsGalleryPage />);

    fireEvent.change(screen.getByPlaceholderText(/YouTube/), {
      target: { value: "https://youtu.be/abc" },
    });
    await act(async () => {
      fireEvent.click(document.getElementById("quick-process-btn")!);
    });
    expect(requireAuth).toHaveBeenCalledWith(expect.any(Function));
    expect(createJob).not.toHaveBeenCalled();
    expect(screen.getByPlaceholderText(/YouTube/)).toHaveValue("https://youtu.be/abc");
  });

  it("processes a link with the last preset when signed in", async () => {
    const createJob = vi.fn().mockResolvedValue(makeJob({ id: "new" }));
    mockUseJobs.mockReturnValue(jobsContext({ createJob }));
    vi.spyOn(apiConfig, "get").mockResolvedValue(config({ face_tracking: false }));
    wrap(<ProjectsGalleryPage />);
    await waitFor(() => expect(apiConfig.get).toHaveBeenCalled());

    fireEvent.change(screen.getByPlaceholderText(/YouTube/), {
      target: { value: "https://youtu.be/abc" },
    });
    fireEvent.change(screen.getByLabelText(/Arahan untuk AI|Instructions for the AI/), {
      target: { value: "find hooks" },
    });
    await act(async () => {
      fireEvent.click(document.getElementById("quick-process-btn")!);
    });
    expect(createJob).toHaveBeenCalledWith(
      expect.objectContaining({
        url: "https://youtu.be/abc",
        options: expect.objectContaining({
          layout: "crop",
          instructions: "find hooks",
          num_clips: 5,
        }),
      }),
    );
  });

  it("rejects an invalid link before calling the API", async () => {
    const createJob = vi.fn();
    mockUseJobs.mockReturnValue(jobsContext({ createJob }));
    wrap(<ProjectsGalleryPage />);
    fireEvent.change(screen.getByPlaceholderText(/YouTube/), { target: { value: "ftp://x" } });
    await act(async () => {
      fireEvent.click(document.getElementById("quick-process-btn")!);
    });
    expect(screen.getByRole("alert")).toHaveTextContent(/http/);
    expect(createJob).not.toHaveBeenCalled();
  });
});

describe("Project page (/app/clips/$id)", () => {
  it("shows a recoverable not-found state for unknown ids", () => {
    mockUseJobs.mockReturnValue(jobsContext({ jobs: [makeJob({ id: "other" })] }));
    wrap(<ProjectClipsDetailPage jobId="missing" />);
    expect(screen.getByText(/Proyek tidak ditemukan|Project not found/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: /Semua Proyek|All Projects/ }));
    expect(mockNavigate).toHaveBeenCalledWith({ to: "/app/clips" });
  });

  it("syncs the active project and links back to the gallery", () => {
    const setActiveJobId = vi.fn();
    mockUseJobs.mockReturnValue(
      jobsContext({ setActiveJobId, jobs: [makeJob({ id: "p1", name: "My Talk" })] }),
    );
    wrap(<ProjectClipsDetailPage jobId="p1" />);
    expect(setActiveJobId).toHaveBeenCalledWith("p1");
    const crumb = screen.getByRole("navigation", { name: "Breadcrumb" });
    expect(within(crumb).getByText("My Talk")).toBeInTheDocument();
    expect(within(crumb).getByRole("link")).toHaveAttribute("href", "/app/clips");
  });
});

// The full Studio form takes ~2.5 s to render in jsdom; parallel runs can double that.
describe("Studio form capability gating", { timeout: 20_000 }, () => {
  it("greys out face tracking and falls back to center crop when the helper is missing", async () => {
    vi.spyOn(apiConfig, "get").mockResolvedValue(config({ face_tracking: false }));
    mockUseJobs.mockReturnValue(jobsContext());
    wrap(<UploadPage />);
    fireEvent.click(screen.getByRole("button", { name: /Tampilkan|Show/ }));

    const face = await screen.findByTestId("layout-face-option");
    await waitFor(() => expect(face).toHaveAttribute("aria-disabled", "true"));
    expect(within(face).getByRole("radio")).toBeDisabled();
    expect(within(face).getByText(/Belum terpasang|Not installed/)).toBeInTheDocument();
    fireEvent.click(face);
    expect(within(face).getByRole("radio")).not.toBeChecked();
  });

  it("keeps face tracking selectable when the helper is installed", async () => {
    mockUseJobs.mockReturnValue(jobsContext());
    wrap(<UploadPage />);
    fireEvent.click(screen.getByRole("button", { name: /Tampilkan|Show/ }));
    const face = await screen.findByTestId("layout-face-option");
    await waitFor(() => expect(face).toHaveAttribute("aria-disabled", "false"));
    expect(within(face).getByRole("radio")).toBeChecked();
  });
});

describe("Desktop (Tauri) transport", () => {
  beforeEach(() => {
    (window as unknown as Record<string, unknown>)["__TAURI_INTERNALS__"] = {};
    vi.mocked(apiConfig.get).mockRestore();
  });

  it("routes API calls through invoke with the core's argument names", async () => {
    mockInvoke.mockImplementation(async (cmd: string) => {
      if (cmd === "get_studio_config") {
        return config({
          paths: { data_dir: "/d", jobs_dir: "/d/jobs", branding_dir: "/d/b", sep: "/" },
        });
      }
      if (cmd === "list_jobs") return [makeJob({ id: "j1" })];
      return makeJob({ id: "j1" });
    });

    expect(await apiJobs.list()).toHaveLength(1);
    expect(mockInvoke).toHaveBeenCalledWith("list_jobs", undefined);

    await apiJobs.create({ path: "/videos/talk.mp4", options: { num_clips: 3 } });
    expect(mockInvoke).toHaveBeenCalledWith("create_job", {
      input: { source_path: "/videos/talk.mp4", url: null, options: { num_clips: 3 } },
    });

    await apiJobs.rerender("j1", { aspect: "1:1", target_clip_ids: ["c1"] });
    expect(mockInvoke).toHaveBeenCalledWith(
      "rerender_job",
      expect.objectContaining({
        jobId: "j1",
        body: expect.objectContaining({ aspect: "1:1", target_clip_ids: ["c1"] }),
      }),
    );

    // Media plays straight from disk through the asset protocol.
    expect(getMediaUrl("j1", "clips/a.mp4")).toBe(
      `asset://localhost/${encodeURIComponent("/d/jobs/j1/clips/a.mp4")}`,
    );
    expect(getMediaUrl("j1", "../../etc/passwd")).toBe(
      `asset://localhost/${encodeURIComponent("/d/jobs/j1/etc/passwd")}`,
    );
  });

  it("turns core errors into ApiError with the HTTP-like status", async () => {
    mockInvoke.mockRejectedValue({
      kind: "auth_required",
      status: 401,
      message: "Silakan masuk terlebih dahulu untuk membuat proyek.",
    });
    await expect(apiJobs.retry("j1")).rejects.toMatchObject({ name: "ApiError", status: 401 });
  });
});
