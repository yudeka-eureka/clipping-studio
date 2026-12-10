import { render, screen, within } from "@testing-library/react";
import {
  Outlet,
  RouterProvider,
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
} from "@tanstack/react-router";
import { describe, expect, it, vi } from "vitest";

import { AppShell } from "@/components/layout/AppShell";
import type { Job } from "@/lib/api";
import { I18nProvider } from "@/lib/i18n";

vi.mock("@/lib/auth-context", () => ({
  useAuth: () => ({ user: null, logout: vi.fn(), openAuthModal: vi.fn() }),
}));
const mockUseJobs = vi.fn();
vi.mock("@/lib/jobs-context", () => ({ useJobs: () => mockUseJobs() }));

const job = (id: string): Job =>
  ({ id, name: `Video ${id}`, status: "done", clips: [] }) as unknown as Job;

/** The real router, so links decide for themselves whether they are active. */
async function openAt(path: string) {
  const root = createRootRoute({
    component: () => (
      <I18nProvider>
        <AppShell>
          <Outlet />
        </AppShell>
      </I18nProvider>
    ),
  });
  const page = () => <p>page</p>;
  const routes = ["/app", "/app/clips", "/app/clips/$id", "/app/settings"].map((p) =>
    createRoute({ getParentRoute: () => root, path: p, component: page }),
  );
  const router = createRouter({
    routeTree: root.addChildren(routes),
    history: createMemoryHistory({ initialEntries: [path] }),
  });
  render(<RouterProvider router={router} />);
  await screen.findByText("page");
}

const highlighted = () =>
  Array.from(document.querySelectorAll<HTMLElement>("#studio-sidebar a[aria-current='page']")).map(
    (a) => a.textContent?.replace(/\s+/g, " ").trim(),
  );

describe("Sidebar highlight", () => {
  // Seven projects: the seventh is not among the six recents.
  mockUseJobs.mockReturnValue({
    jobs: ["a", "b", "c", "d", "e", "f", "g"].map(job),
    setActiveJobId: vi.fn(),
  });

  it("marks only the open project, not Projects as well", async () => {
    await openAt("/app/clips/b");
    expect(highlighted()).toHaveLength(1);
    expect(highlighted()[0]).toMatch(/Video b/);
    const nav = screen.getByRole("navigation", { name: "Studio navigation" });
    expect(within(nav).getByRole("link", { name: /Proyek|Projects/ })).not.toHaveAttribute(
      "aria-current",
    );
  });

  it("marks Projects on the project list", async () => {
    await openAt("/app/clips");
    expect(highlighted()).toEqual([expect.stringMatching(/Proyek|Projects/)]);
  });

  it("keeps Projects marked for a project that is not in Recents", async () => {
    await openAt("/app/clips/g");
    expect(highlighted()).toEqual([expect.stringMatching(/Proyek|Projects/)]);
  });

  it("marks New project on the Studio page", async () => {
    await openAt("/app");
    // The logo links to the Studio page too, so it is current there and nowhere else.
    expect(highlighted()).toEqual(["Clipping Studio", expect.stringMatching(/Klip Baru|New Clip/)]);
  });

  it("does not call the breadcrumb's Projects link the current page", async () => {
    await openAt("/app/clips/b");
    const crumbs = screen.getByRole("navigation", { name: "Breadcrumb" });
    const current = within(crumbs).getAllByText(
      (_, el) => el?.getAttribute("aria-current") === "page",
    );
    expect(current.map((el) => el.textContent)).toEqual(["Video b"]);
  });
});
