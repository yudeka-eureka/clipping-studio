import { createFileRoute, Outlet } from "@tanstack/react-router";
import { AppShell } from "@/components/layout/AppShell";
import { JobsProvider } from "@/lib/jobs-context";

export const Route = createFileRoute("/app")({
  component: AppLayout,
});

/**
 * Browse-first workspace: guests can open projects, the Studio form and Settings. Actions that
 * start work (create, retry, rerender, publish) ask for sign-in through `useAuth().requireAuth`.
 */
function AppLayout() {
  return (
    <JobsProvider>
      <AppShell>
        <Outlet />
      </AppShell>
    </JobsProvider>
  );
}
