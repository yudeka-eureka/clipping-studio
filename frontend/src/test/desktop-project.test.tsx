import type { ReactNode } from "react";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { TranscriptPanel } from "@/components/desktop/TranscriptPanel";
import { ProjectClipsDetailPage } from "@/components/pages/ProjectClipsDetailPage";
import type { Clip, Job } from "@/lib/api";
import type { Transcript } from "@/lib/desktop-api";
import { I18nProvider } from "@/lib/i18n";
import { languageLabel } from "@/lib/languages";
import { clock, inClip } from "@/lib/transcript";

vi.mock("@tanstack/react-router", () => ({
  useNavigate: () => vi.fn(),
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
const mockUseAuth = vi.fn();
vi.mock("@/lib/auth-context", () => ({ useAuth: () => mockUseAuth() }));
const mockUseJobs = vi.fn();
vi.mock("@/lib/jobs-context", () => ({ useJobs: () => mockUseJobs() }));

const wrap = (ui: ReactNode) => render(<I18nProvider>{ui}</I18nProvider>);

const CLIP = {
  id: "k1",
  title: "Satelit pertama",
  start: 10,
  end: 25,
  hook: "Sinyal aneh dari luar angkasa",
  reason: "Pembuka yang bikin penasaran.",
  score: 88,
  hashtags: ["sejarah"],
  status: "ready",
  file: null,
} as unknown as Clip;

function job(over: Partial<Job> = {}): Job {
  return {
    id: "j1",
    name: "Satelit",
    status: "done",
    progress: 1,
    clips: [CLIP],
    logs: [],
    options: {},
    source: null,
    ...over,
  } as unknown as Job;
}

const TRANSCRIPT: Transcript = {
  language: "id",
  language_name: "Indonesian",
  model: "small",
  words: 1234,
  lines: [
    { start: 0, end: 6.1, text: "Pada tahun 1957, sebuah sinyal aneh muncul dari luar angkasa." },
    { start: 9.6, end: 14.7, text: "Sinyal ini tertangkap di seluruh dunia." },
    { start: 14.7, end: 21.2, text: "Bukan dari pesawat, juga bukan dari bumi," },
    { start: 24.9, end: 30, text: "tapi dari benda baru yang mengelilingi bumi." },
    { start: 3725, end: 3730, text: "Penutup." },
  ],
};

function core(transcript: Transcript | null = TRANSCRIPT) {
  invoke.mockImplementation(async (cmd: string) => {
    if (cmd === "get_transcript") return transcript;
    throw { kind: "not_found", status: 404, message: `unexpected ${cmd}` };
  });
}

beforeEach(() => {
  vi.clearAllMocks();
  (window as unknown as Record<string, unknown>)["__TAURI_INTERNALS__"] = {};
  mockUseAuth.mockReturnValue({ user: null, requireAuth: vi.fn(() => true) });
});

afterEach(() => {
  delete (window as unknown as Record<string, unknown>)["__TAURI_INTERNALS__"];
});

describe("Transcript helpers", () => {
  it("formats times and finds the clip's lines", () => {
    expect([clock(0), clock(75.9), clock(3725)]).toEqual(["0:00", "1:15", "1:02:05"]);
    // A line that only overlaps the clip's start or end still belongs to it.
    expect(inClip({ start: 9.6, end: 14.7, text: "" }, CLIP)).toBe(true);
    expect(inClip({ start: 24.9, end: 30, text: "" }, CLIP)).toBe(true);
    expect(inClip({ start: 0, end: 6.1, text: "" }, CLIP)).toBe(false);
    expect(inClip({ start: 0, end: 6.1, text: "" }, null)).toBe(false);
  });

  it("names whisper languages in the UI language", () => {
    expect(languageLabel("ja", "id")).toBe("Jepang");
    expect(languageLabel("ja", "en")).toBe("Japanese");
    // whisper's own code for Javanese is not ISO; the core's label is the fallback.
    expect(languageLabel("jw", "en", "Javanese")).toBe("Javanese");
    expect(languageLabel("xx-unknown", "en", "Fallback")).toBe("Fallback");
  });
});

describe("Transcript panel", () => {
  it("lists the whole transcript and marks the selected clip", async () => {
    core();
    wrap(<TranscriptPanel job={job()} clip={CLIP} />);
    const list = await screen.findByRole("list");
    expect(invoke).toHaveBeenCalledWith("get_transcript", { jobId: "j1" });
    expect(list).toHaveAttribute("lang", "id");
    const items = within(list).getAllByRole("listitem");
    expect(items).toHaveLength(5);
    expect(items.map((li) => li.hasAttribute("data-in-clip"))).toEqual([
      false,
      true,
      true,
      true,
      false,
    ]);
    expect(items[4]).toHaveTextContent("1:02:05");
    // Screen readers hear where the clip starts.
    expect(
      within(items[1]!).getByText(/Bagian klip terpilih|Part of the selected clip/),
    ).toHaveClass("sr-only");
    expect(screen.getByText("Indonesia")).toBeInTheDocument();
    expect(screen.getByText(/1[.,]234 (kata|words) · Whisper small/)).toBeInTheDocument();
  });

  it("copies the transcript with timestamps", async () => {
    core();
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText } });
    wrap(<TranscriptPanel job={job()} clip={null} />);
    const button = await screen.findByRole("button", { name: /Salin|Copy/ });
    await act(async () => {
      fireEvent.click(button);
    });
    expect(writeText).toHaveBeenCalledTimes(1);
    const text = writeText.mock.calls[0]![0] as string;
    expect(text.split("\n")[0]).toBe(
      "[0:00] Pada tahun 1957, sebuah sinyal aneh muncul dari luar angkasa.",
    );
    expect(text.split("\n")).toHaveLength(5);
  });

  it("waits for whisper while the project runs, and says when there is none", async () => {
    core(null);
    const { unmount } = wrap(
      <TranscriptPanel job={job({ status: "transcribing", clips: [] })} clip={null} />,
    );
    expect(
      await screen.findByText(/setelah Whisper selesai|when Whisper finishes/),
    ).toBeInTheDocument();
    unmount();
    wrap(<TranscriptPanel job={job({ clips: [] })} clip={null} />);
    expect(await screen.findByText(/tidak punya transkrip|has no transcript/)).toBeInTheDocument();
  });

  it("looks again when the project moves past transcription", async () => {
    let ready: Transcript | null = null;
    invoke.mockImplementation(async () => ready);
    const view = wrap(
      <TranscriptPanel job={job({ status: "transcribing", clips: [] })} clip={null} />,
    );
    await screen.findByText(/setelah Whisper selesai|when Whisper finishes/);
    ready = TRANSCRIPT;
    view.rerender(
      <I18nProvider>
        <TranscriptPanel job={job({ status: "analyzing", clips: [] })} clip={null} />
      </I18nProvider>,
    );
    expect(await screen.findByText("Penutup.")).toBeInTheDocument();
    expect(invoke).toHaveBeenCalledTimes(2);
  });
});

// The project page renders the whole studio; give jsdom time.
describe("Project page on desktop", { timeout: 20_000 }, () => {
  const jobs = (j: Job) =>
    mockUseJobs.mockReturnValue({
      jobs: [j],
      loading: false,
      setActiveJobId: vi.fn(),
      retryJob: vi.fn(),
      rerenderJob: vi.fn(),
      cancelJob: vi.fn(),
      publishClip: vi.fn(),
    });

  it("puts the transcript next to the AI's hook and reason", async () => {
    core();
    jobs(job());
    wrap(<ProjectClipsDetailPage jobId="j1" />);
    const hookTab = screen.getByRole("tab", { name: /Hook AI & Alasan|AI Hook & Reason/ });
    const transcriptTab = screen.getByRole("tab", { name: /Transkrip|Transcript/ });
    // With clips, the AI's reasons come first.
    expect(hookTab).toHaveAttribute("aria-selected", "true");
    expect(screen.getByText("Pembuka yang bikin penasaran.")).toBeInTheDocument();

    fireEvent.mouseDown(transcriptTab);
    expect(transcriptTab).toHaveAttribute("aria-selected", "true");
    expect(await screen.findByText("Sinyal ini tertangkap di seluruh dunia.")).toBeInTheDocument();
    expect(screen.queryByText("Pembuka yang bikin penasaran.")).toBeNull();
  });

  it("opens on the transcript while there are no clips yet", async () => {
    core();
    jobs(job({ status: "analyzing", clips: [] }));
    wrap(<ProjectClipsDetailPage jobId="j1" />);
    expect(screen.getByRole("tab", { name: /Transkrip|Transcript/ })).toHaveAttribute(
      "aria-selected",
      "true",
    );
    await waitFor(() => expect(screen.getAllByRole("listitem").length).toBeGreaterThan(0));
  });

  it("keeps the web layout without tabs", () => {
    delete (window as unknown as Record<string, unknown>)["__TAURI_INTERNALS__"];
    jobs(job());
    wrap(<ProjectClipsDetailPage jobId="j1" />);
    expect(screen.queryByRole("tab")).toBeNull();
    expect(screen.getByText(/Hook AI & Alasan|AI Hook & Reason/)).toBeInTheDocument();
    expect(invoke).not.toHaveBeenCalled();
  });
});
