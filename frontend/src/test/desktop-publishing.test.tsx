import type { ReactNode } from "react";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { PublishDialog } from "@/components/desktop/PublishDialog";
import { PublishingSettings } from "@/components/desktop/PublishingSettings";
import type { Clip, Job } from "@/lib/api";
import type { BufferAccount, BufferChannel, MediaHostView } from "@/lib/desktop-api";
import { I18nProvider } from "@/lib/i18n";
import { defaultPostText, localToIso } from "@/lib/publishing";

vi.mock("@tanstack/react-router", () => ({ useNavigate: () => vi.fn() }));
const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invoke(...args),
  convertFileSrc: (p: string) => p,
}));
const openUrl = vi.fn();
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: (u: string) => openUrl(u) }));

const wrap = (ui: ReactNode) => render(<I18nProvider>{ui}</I18nProvider>);

function host(provider: MediaHostView["provider"] = ""): MediaHostView {
  return {
    provider,
    cloudinary: {
      cloud_name: provider === "cloudinary" ? "demo" : "",
      api_key: provider === "cloudinary" ? "123" : "",
      has_api_secret: provider === "cloudinary",
      configured: provider === "cloudinary",
    },
    r2: {
      account_id: "",
      access_key_id: "",
      has_secret_access_key: false,
      bucket: "",
      public_url: "",
      configured: false,
    },
  };
}

const channel = (over: Partial<BufferChannel>): BufferChannel => ({
  id: "c1",
  key: "a:c1",
  name: "kanal",
  displayName: "Kanal Utama",
  service: "tiktok",
  isDisconnected: false,
  isLocked: false,
  supportsVideo: true,
  organization: "Org",
  account_id: "a",
  account: "Kantor",
  ...over,
});

const CLIP: Clip = {
  id: "k1",
  title: "Judul klip",
  start: 0,
  end: 20,
  hook: "",
  reason: "",
  score: 80,
  hashtags: ["viral", "#podcast"],
  status: "ready",
  progress: 1,
  error: null,
  file: "clips/k1.mp4",
  srt: null,
  vtt: null,
};

const JOB = { id: "j1", clips: [CLIP] } as unknown as Job;

beforeEach(() => {
  vi.clearAllMocks();
  (window as unknown as Record<string, unknown>)["__TAURI_INTERNALS__"] = {};
});

describe("publishing helpers", () => {
  it("suggests the title plus hashtags and converts local times to UTC", () => {
    expect(defaultPostText(CLIP)).toBe("Judul klip\n\n#viral #podcast");
    expect(defaultPostText({ ...CLIP, hashtags: [] })).toBe("Judul klip");
    expect(localToIso("")).toBeNull();
    expect(localToIso("bukan tanggal")).toBeNull();
    expect(localToIso("2030-01-02T03:04")).toBe(new Date("2030-01-02T03:04").toISOString());
  });
});

describe("Settings → Publikasi", () => {
  function core() {
    let accounts: BufferAccount[] = [];
    let view = host();
    invoke.mockImplementation(async (cmd: string, args: Record<string, unknown> = {}) => {
      switch (cmd) {
        case "buffer_accounts":
          return { accounts };
        case "add_buffer_account":
          accounts = [{ id: "a1", label: "Kantor", key_hint: "…9xyz" }];
          return { added: { id: "a1", label: "Kantor" }, accounts };
        case "remove_buffer_account":
          accounts = accounts.filter((a) => a.id !== args["accountId"]);
          return { accounts };
        case "get_media_host":
          return view;
        case "save_media_host":
          view = host("cloudinary");
          return view;
        case "test_media_host":
          return { ok: true, message: "Terhubung ke Cloudinary (cloud “demo”)." };
        default:
          throw new Error(`unexpected ${cmd}`);
      }
    });
  }

  it("adds a Buffer account by key and removes it after confirming", async () => {
    core();
    wrap(<PublishingSettings />);
    expect(await screen.findByText("Belum ada akun Buffer.")).toBeInTheDocument();
    fireEvent.change(screen.getByLabelText("API key Buffer"), { target: { value: "secret-9xyz" } });
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "Tambah akun" }));
    });
    expect(invoke).toHaveBeenCalledWith("add_buffer_account", { label: "", apiKey: "secret-9xyz" });
    expect(await screen.findByText("…9xyz")).toBeInTheDocument();
    expect((screen.getByLabelText("API key Buffer") as HTMLInputElement).value).toBe("");

    fireEvent.click(screen.getByRole("button", { name: "Hapus akun" }));
    const dialog = await screen.findByRole("alertdialog");
    await act(async () => {
      fireEvent.click(within(dialog).getByRole("button", { name: "Hapus akun" }));
    });
    expect(invoke).toHaveBeenCalledWith("remove_buffer_account", { accountId: "a1" });
    expect(await screen.findByText("Belum ada akun Buffer.")).toBeInTheDocument();
  });

  it("saves video host credentials without echoing the secret back", async () => {
    core();
    wrap(<PublishingSettings />);
    expect(await screen.findByText(/Belum diatur/)).toBeInTheDocument();
    const test = screen.getByRole("button", { name: "Tes koneksi" });
    expect(test).toBeDisabled();
    fireEvent.change(screen.getByLabelText("Cloud name"), { target: { value: "demo" } });
    fireEvent.change(screen.getByLabelText("API key"), { target: { value: "123" } });
    fireEvent.change(screen.getByLabelText("API secret"), { target: { value: "shh" } });
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "Simpan & pakai" }));
    });
    expect(invoke).toHaveBeenCalledWith("save_media_host", {
      provider: "cloudinary",
      credentials: { cloud_name: "demo", api_key: "123", api_secret: "shh" },
    });
    expect(await screen.findByText("Dipakai sekarang: Cloudinary")).toBeInTheDocument();
    const secret = screen.getByLabelText("API secret") as HTMLInputElement;
    expect(secret.value).toBe("");
    expect(secret.placeholder).toMatch(/Sudah tersimpan/);
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "Tes koneksi" }));
    });
    expect(invoke).toHaveBeenCalledWith("test_media_host", { provider: "cloudinary" });

    fireEvent.change(screen.getByLabelText("Layanan"), { target: { value: "r2" } });
    expect(screen.getByLabelText("URL publik bucket")).toBeInTheDocument();
  });
});

describe("Publish dialog", () => {
  function core(opts: { host?: MediaHostView; channels?: BufferChannel[] } = {}) {
    invoke.mockImplementation(async (cmd: string) => {
      switch (cmd) {
        case "buffer_channels":
          return {
            channels: opts.channels ?? [channel({})],
            errors: [],
            accounts: [{ id: "a", label: "Kantor", key_hint: "…1234" }],
          };
        case "get_media_host":
          return opts.host ?? host("cloudinary");
        case "publish_clip":
          return JOB;
        default:
          throw new Error(`unexpected ${cmd}`);
      }
    });
  }

  it("posts to the chosen channels with the suggested text", async () => {
    core({
      channels: [
        channel({}),
        channel({ id: "c2", key: "a:c2", displayName: "Lama", isDisconnected: true }),
      ],
    });
    wrap(<PublishDialog open onOpenChange={() => {}} job={JOB} clip={CLIP} />);
    const main = await screen.findByRole("checkbox", { name: /Kanal Utama/ });
    expect(screen.getByRole("checkbox", { name: /Lama/ })).toBeDisabled();
    // The only usable channel is preselected.
    await waitFor(() => expect(main).toBeChecked());
    expect((screen.getByLabelText("Teks posting") as HTMLTextAreaElement).value).toBe(
      "Judul klip\n\n#viral #podcast",
    );
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "Posting ke 1 channel" }));
    });
    expect(invoke).toHaveBeenCalledWith("publish_clip", {
      jobId: "j1",
      clipId: "k1",
      body: {
        channel_ids: ["a:c1"],
        text: "Judul klip\n\n#viral #podcast",
        mode: "addToQueue",
        due_at: null,
      },
    });
  });

  it("needs a future time for scheduled posts", async () => {
    core();
    wrap(<PublishDialog open onOpenChange={() => {}} job={JOB} clip={CLIP} />);
    await waitFor(() =>
      expect(screen.getByRole("checkbox", { name: /Kanal Utama/ })).toBeChecked(),
    );
    fireEvent.change(screen.getByLabelText("Waktu posting"), {
      target: { value: "customScheduled" },
    });
    const submit = screen.getByRole("button", { name: "Posting ke 1 channel" });
    expect(submit).toBeDisabled();
    fireEvent.change(screen.getByLabelText("Tanggal & jam"), {
      target: { value: "2001-01-01T10:00" },
    });
    expect(screen.getByText("Pilih tanggal & jam yang belum lewat.")).toBeInTheDocument();
    expect(submit).toBeDisabled();
    fireEvent.change(screen.getByLabelText("Tanggal & jam"), {
      target: { value: "2099-06-01T10:00" },
    });
    expect(submit).toBeEnabled();
    await act(async () => {
      fireEvent.click(submit);
    });
    expect(invoke).toHaveBeenCalledWith(
      "publish_clip",
      expect.objectContaining({
        body: expect.objectContaining({
          mode: "customScheduled",
          due_at: new Date("2099-06-01T10:00").toISOString(),
        }),
      }),
    );
  });

  it("explains a missing video host and shows the last attempt", async () => {
    core({ host: host("") });
    const clip: Clip = {
      ...CLIP,
      publish: {
        status: "done",
        progress: 1,
        error: null,
        results: [
          {
            channel_id: "c1",
            channel: "Kanal Utama",
            service: "tiktok",
            ok: true,
            post_id: "p1",
            status: "sent",
            link: "https://tiktok.example/p1",
          },
        ],
      },
    };
    wrap(<PublishDialog open onOpenChange={() => {}} job={JOB} clip={clip} />);
    expect(await screen.findByText(/Hosting video belum diatur/)).toBeInTheDocument();
    expect(screen.getByRole("status")).toHaveTextContent("Terkirim ke Buffer");
    fireEvent.click(screen.getByRole("button", { name: "Lihat post" }));
    expect(openUrl).toHaveBeenCalledWith("https://tiktok.example/p1");
    await waitFor(() =>
      expect(screen.getByRole("checkbox", { name: /Kanal Utama/ })).toBeChecked(),
    );
    expect(screen.getByRole("button", { name: "Posting ke 1 channel" })).toBeDisabled();
  });
});
