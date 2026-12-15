import { Link, useNavigate, useRouterState } from "@tanstack/react-router";
import { useEffect, useState, type ReactNode } from "react";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuTrigger,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuSeparator,
} from "@/components/ui/dropdown-menu";
import { useAuth } from "@/lib/auth-context";
import { useJobs } from "@/lib/jobs-context";
import { useI18n } from "@/lib/i18n";
import { isActiveProject } from "@/lib/projects";
import { isTauri } from "@/lib/runtime";

const LOGO_URL = "/logo.svg?v=3";
export const PROFILE_URL =
  "https://lh3.googleusercontent.com/aida-public/AB6AXuDbF9oYmtvNImP3MhYMJS1zUvoiGJGUh6kzqHC0bqyafAkh3aKb6Gq9GSOP_Av-sZ2EkOVmvdNaM_zHrhAHgPVzFyFUy9RQ-8cw6h_kRTsHObkZQ8P9OpLRhEWvEyhldNxIHxpK0Fv0aWQyemvph8nUyjuwEStD9K3O1zNT0pQ5uK9a6DlAiNwwTyk9RZ8EWRYpEn38adCHB40IDUUXxkB3569-WeVMwZit2EqAiD9D";

const navBase =
  "group flex items-center gap-2 w-full px-2 py-2 rounded-full transition-all relative";
const navInactive = "text-on-surface-variant hover:bg-surface-container-high hover:text-on-surface";
const navActive = "bg-primary-fixed text-on-primary-fixed";

function NavItem({
  to,
  icon,
  label,
  dot,
  exact,
  onNavigate,
}: {
  to: "/app" | "/app/clips" | "/app/settings";
  icon: string;
  label: string;
  dot?: boolean;
  /** Active only on `to` itself, not on the pages below it. */
  exact?: boolean;
  onNavigate?: () => void;
}) {
  return (
    <Link
      to={to}
      activeOptions={{ exact: to === "/app" || !!exact }}
      onClick={onNavigate}
      className={navBase}
      activeProps={{ className: navActive, "aria-current": "page" }}
      inactiveProps={{ className: navInactive }}
    >
      <div className="relative flex items-center justify-center w-8 h-8 shrink-0 rounded-full transition-colors">
        <span className="material-symbols-outlined text-[24px]">{icon}</span>
        {dot && (
          <span className="absolute top-1 right-2 w-2 h-2 rounded-full bg-primary ring-2 ring-surface-container-low"></span>
        )}
      </div>
      <span className="font-label-sm text-label-sm text-left font-medium leading-none">
        {label}
      </span>
    </Link>
  );
}

function Sidebar({ mobileOpen, onClose }: { mobileOpen: boolean; onClose: () => void }) {
  const { user, logout, openAuthModal } = useAuth();
  const { jobs, setActiveJobId } = useJobs();
  const { t } = useI18n();
  const navigate = useNavigate();

  const displayName = user?.display_name || user?.username || "Guest User";
  const userAvatar = user?.avatar_url || PROFILE_URL;
  const recentJobs = jobs.slice(0, 6);
  // On a project page, the project's own entry in Recents is the highlighted one; Projects stays
  // highlighted only when that project is not listed there.
  const pathname = useRouterState({ select: (s) => s.location.pathname });
  const openProject = projectIdFromPath(pathname);
  const projectListed = !!openProject && recentJobs.some((j) => j.id === openProject);

  const handleLogout = async () => {
    onClose();
    await logout();
    // The desktop app has no landing page; stay in the (browse-first) workspace.
    navigate({ to: isTauri() ? "/app/clips" : "/" });
  };

  return (
    <aside
      id="studio-sidebar"
      aria-label="Studio sidebar"
      className={`fixed left-0 top-0 h-dvh w-64 max-w-[82vw] lg:w-(--studio-sidebar-width) bg-surface-container-low border-r border-outline-variant/40 z-50 flex flex-col px-3 py-space-md transition-transform duration-200 ease-out ${
        mobileOpen
          ? "translate-x-0 visible shadow-2xl"
          : "-translate-x-full invisible lg:visible lg:translate-x-0"
      }`}
    >
      <div className="flex items-center justify-between gap-2 pb-space-lg shrink-0">
        {/* Exact: otherwise every /app page would announce the logo as the current page. */}
        <Link
          to="/app"
          activeOptions={{ exact: true }}
          onClick={onClose}
          className="flex items-center gap-2 px-2 min-w-0"
        >
          <img
            alt="Clipping Studio Logo"
            className="h-8 w-8 shrink-0 object-contain"
            src={LOGO_URL}
          />
          <span className="text-title-sm font-semibold text-primary truncate">Clipping Studio</span>
        </Link>
        <button
          type="button"
          onClick={onClose}
          aria-label={t.sidebar.closeMenu}
          className="lg:hidden w-10 h-10 rounded-full flex items-center justify-center text-on-surface-variant hover:bg-surface-container-high hover:text-on-surface shrink-0"
        >
          <span className="material-symbols-outlined text-[20px]">close</span>
        </button>
      </div>
      <nav aria-label="Studio navigation" className="flex flex-col gap-2 shrink-0">
        <NavItem
          to="/app/clips"
          icon="video_library"
          label={t.sidebar.projects}
          dot={jobs.some(isActiveProject)}
          exact={projectListed}
          onNavigate={onClose}
        />
        <NavItem to="/app" icon="movie_creation" label={t.sidebar.newClip} onNavigate={onClose} />
      </nav>
      <section
        aria-label="Projects by video source"
        className="flex-1 min-h-0 overflow-y-auto mt-space-lg"
      >
        <div className="flex items-center justify-between px-2 mb-3 text-on-surface-variant">
          <span className="text-label-sm font-medium">{t.sidebar.recents}&nbsp;</span>
          <span className="text-label-sm">{jobs.length}</span>
        </div>
        <div className="space-y-3">
          {recentJobs.length === 0 ? (
            <div className="px-2 py-4 text-center">
              <span className="material-symbols-outlined text-outline text-[24px]">video_file</span>
              <p className="text-label-sm text-outline mt-1">{t.sidebar.noProjects}</p>
              <p className="text-[11px] text-outline">{t.sidebar.uploadToStart}</p>
            </div>
          ) : (
            recentJobs.map((job) => {
              const clipCount = job.clips ? job.clips.length : 0;
              const subtitle =
                job.status === "done"
                  ? t.sidebar.readyCount.replace("{count}", String(clipCount))
                  : job.status === "error"
                    ? t.sidebar.failed
                    : job.stage ||
                      (job.status === "queued" ? t.sidebar.queued : t.common.processing);

              return (
                <Button
                  key={job.id}
                  asChild
                  variant="ghost"
                  className="w-full h-auto justify-start gap-2 px-2 py-2 whitespace-normal text-left hover:bg-surface-container-high hover:text-on-surface"
                  onClick={() => {
                    setActiveJobId(job.id);
                    onClose();
                  }}
                >
                  <Link
                    to="/app/clips/$id"
                    params={{ id: job.id }}
                    activeProps={{
                      className: "bg-primary-fixed/60 text-on-primary-fixed",
                      "aria-current": "page",
                    }}
                  >
                    <span className="material-symbols-outlined text-primary text-[20px] shrink-0">
                      smart_display
                    </span>
                    <span className="min-w-0 flex-1">
                      <span className="block text-label-md font-medium break-words truncate">
                        {job.name || t.sidebar.untitledVideo}
                      </span>
                      <span className="block text-label-sm text-outline mt-1 truncate">
                        {subtitle}
                      </span>
                    </span>
                    <span className="material-symbols-outlined text-[16px] shrink-0 text-on-surface-variant">
                      chevron_right
                    </span>
                  </Link>
                </Button>
              );
            })
          )}
        </div>
      </section>
      <div className="shrink-0 pt-space-md border-t border-outline-variant/40">
        {user ? (
          <div className="flex items-center justify-between gap-1 px-2 py-2 mb-3 rounded-md bg-secondary-container text-on-secondary-container">
            <span className="text-label-md font-semibold truncate">@{user.username}</span>
            <span className="text-label-sm shrink-0">{t.common.active}</span>
          </div>
        ) : (
          <div className="mb-3 rounded-md bg-secondary-container px-2.5 py-2 text-on-secondary-container">
            <p className="text-label-md font-semibold">{t.sidebar.guestTitle}</p>
            <p className="mt-0.5 text-label-sm">{t.sidebar.guestDesc}</p>
            <button
              type="button"
              onClick={() => {
                onClose();
                openAuthModal("signin");
              }}
              className="mt-2 w-full rounded-full bg-primary px-3 py-1.5 text-label-md font-medium text-on-primary hover:bg-primary/90 cursor-pointer"
            >
              {t.sidebar.signIn}
            </button>
          </div>
        )}
        <div className="flex items-center justify-between gap-2">
          <DropdownMenu>
            <DropdownMenuTrigger asChild>
              <Button
                variant="ghost"
                aria-label="Open account menu"
                className="h-11 flex-1 min-w-0 justify-start px-1 gap-2 hover:bg-surface-container-high hover:text-on-surface"
              >
                <img
                  alt={displayName}
                  className="w-8 h-8 shrink-0 rounded-full object-cover"
                  src={userAvatar}
                />
                <span className="truncate text-label-md">{displayName}</span>
                <span className="material-symbols-outlined text-[16px]">expand_less</span>
              </Button>
            </DropdownMenuTrigger>
            <DropdownMenuContent side="top" align="start" sideOffset={8} className="w-52 z-[60]">
              <DropdownMenuLabel>
                <div className="font-semibold text-sm">{displayName}</div>
                {user?.email && (
                  <div className="text-xs text-on-surface-variant font-normal truncate">
                    {user.email}
                  </div>
                )}
              </DropdownMenuLabel>
              <DropdownMenuSeparator />
              {user ? (
                <>
                  <DropdownMenuItem asChild>
                    <Link to="/app/settings" onClick={onClose}>
                      <span className="material-symbols-outlined text-[18px]">settings</span>
                      {t.sidebar.settings}
                    </Link>
                  </DropdownMenuItem>
                  <DropdownMenuSeparator />
                  <DropdownMenuItem onClick={handleLogout} className="text-red-500 cursor-pointer">
                    <span className="material-symbols-outlined text-[18px]">logout</span>
                    {t.sidebar.signOut}
                  </DropdownMenuItem>
                </>
              ) : (
                <DropdownMenuItem
                  onClick={() => {
                    onClose();
                    openAuthModal("signin");
                  }}
                  className="cursor-pointer"
                >
                  <span className="material-symbols-outlined text-[18px]">login</span>
                  {t.sidebar.signIn}
                </DropdownMenuItem>
              )}
            </DropdownMenuContent>
          </DropdownMenu>
          <Button
            asChild
            variant="ghost"
            size="icon"
            className="shrink-0 text-on-surface-variant hover:bg-surface-container-high hover:text-on-surface"
          >
            <Link
              to="/app/settings"
              onClick={onClose}
              aria-label={t.sidebar.settings}
              title={t.sidebar.settings}
            >
              <span className="material-symbols-outlined text-[22px]">settings</span>
            </Link>
          </Button>
        </div>
      </div>
    </aside>
  );
}

/** The project id on `/app/clips/<id>`, else `null`. */
function projectIdFromPath(pathname: string): string | null {
  const id = /^\/app\/clips\/([^/]+)\/?$/.exec(pathname)?.[1];
  return id ? decodeURIComponent(id) : null;
}

/** Where the user is: Projects, Projects / <name>, New Project, or Settings. */
function Breadcrumb() {
  const { t } = useI18n();
  const { jobs } = useJobs();
  const pathname = useRouterState({ select: (s) => s.location.pathname });
  const projectId = projectIdFromPath(pathname);

  if (projectId) {
    const job = jobs.find((j) => j.id === projectId);
    return (
      <nav aria-label="Breadcrumb" className="flex min-w-0 items-center gap-1.5">
        <Link
          to="/app/clips"
          activeOptions={{ exact: true }}
          aria-label={t.header.back}
          title={t.header.back}
          className="flex h-8 w-8 shrink-0 items-center justify-center rounded-full text-on-surface-variant hover:bg-surface-container hover:text-on-surface"
        >
          <span className="material-symbols-outlined text-[20px]">arrow_back</span>
        </Link>
        <Link
          to="/app/clips"
          activeOptions={{ exact: true }}
          className="hidden shrink-0 font-title-sm text-title-sm font-medium text-on-surface-variant hover:text-on-surface sm:inline"
        >
          {t.header.projects}
        </Link>
        <span className="hidden text-outline sm:inline" aria-hidden="true">
          /
        </span>
        <span
          aria-current="page"
          className="truncate font-title-sm text-title-sm font-medium text-on-surface"
        >
          {job?.name || t.sidebar.untitledVideo}
        </span>
      </nav>
    );
  }

  const label = pathname.startsWith("/app/settings")
    ? t.header.settings
    : pathname.startsWith("/app/clips")
      ? t.header.projects
      : t.header.newProject;
  return (
    <span className="truncate font-title-sm text-title-sm font-medium text-on-surface">
      {label}
    </span>
  );
}

function Header({
  mobileMenuOpen,
  onOpenMobileMenu,
}: {
  mobileMenuOpen: boolean;
  onOpenMobileMenu: () => void;
}) {
  const { t, locale, toggleLocale } = useI18n();
  const { user, openAuthModal } = useAuth();

  return (
    <header className="fixed top-0 left-0 lg:left-(--studio-sidebar-width) right-0 h-16 bg-surface/85 backdrop-blur-xl z-40 shadow-[0_1px_8px_rgba(0,0,0,0.04)]">
      <div className="w-full h-full px-3 sm:px-space-md flex items-center justify-between gap-2">
        <div className="flex items-center gap-1.5 sm:gap-space-xs min-w-0">
          <button
            type="button"
            onClick={onOpenMobileMenu}
            aria-label={t.sidebar.openMenu}
            aria-expanded={mobileMenuOpen}
            aria-controls="studio-sidebar"
            className="lg:hidden w-11 h-11 -ml-1.5 rounded-full flex items-center justify-center text-on-surface hover:bg-surface-container transition-colors shrink-0"
          >
            <span className="material-symbols-outlined text-[24px]">menu</span>
          </button>
          <Breadcrumb />
        </div>
        <div className="flex items-center gap-1.5 sm:gap-space-sm shrink-0">
          {!user && (
            <button
              type="button"
              onClick={() => openAuthModal("signin")}
              className="flex items-center gap-1.5 rounded-full bg-primary px-3.5 py-1.5 text-label-md font-medium text-on-primary shadow-xs hover:bg-primary/90 cursor-pointer"
            >
              <span className="material-symbols-outlined text-[18px]">login</span>
              <span>{t.header.signIn}</span>
            </button>
          )}
          <Link
            to="/app/settings"
            className="hidden md:flex items-center gap-space-xs px-space-sm py-1.5 rounded-full bg-surface-container hover:bg-surface-container-high text-on-surface text-label-md font-label-md transition-colors"
          >
            <span className="material-symbols-outlined text-[18px] text-primary">tune</span>
            <span>{t.header.exportPresets}</span>
          </Link>
          <button
            type="button"
            className="hidden lg:flex items-center gap-1.5 px-space-sm py-1.5 rounded-full bg-surface-container-low hover:bg-surface-container text-on-surface font-label-md text-label-md transition-colors"
          >
            <span className="font-medium">{t.header.personalWorkspace}</span>
            <span className="material-symbols-outlined text-[16px] text-on-surface-variant">
              arrow_drop_down
            </span>
          </button>

          {/* Language Switcher button - replacing the prototype appearance button */}
          <button
            onClick={toggleLocale}
            className="flex items-center gap-1.5 px-2.5 py-1.5 rounded-full border border-outline-variant/60 bg-surface-container-low hover:bg-surface-container text-on-surface transition-all cursor-pointer shadow-2xs group"
            type="button"
            title={t.header.switchLang}
            aria-label={t.header.switchLang}
          >
            <span className="material-symbols-outlined text-[18px] text-primary group-hover:rotate-12 transition-transform">
              translate
            </span>
            <span className="font-label-sm text-[12px] font-bold tracking-wider text-on-surface uppercase">
              {locale.toUpperCase()}
            </span>
          </button>

          <button
            className="w-9 h-9 rounded-full flex items-center justify-center text-on-surface-variant hover:text-on-surface hover:bg-surface-container transition-colors"
            type="button"
            aria-label={t.header.notifications}
            title={t.header.notifications}
          >
            <span className="material-symbols-outlined text-[20px]">notifications</span>
          </button>
        </div>
      </div>
    </header>
  );
}

export function AppShell({ children }: { children: ReactNode }) {
  const [mobileMenuOpen, setMobileMenuOpen] = useState(false);

  useEffect(() => {
    if (!mobileMenuOpen) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        setMobileMenuOpen(false);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [mobileMenuOpen]);

  return (
    <div className="bg-surface font-body-md text-on-surface antialiased min-h-screen">
      {mobileMenuOpen && (
        <div
          aria-hidden="true"
          className="fixed inset-0 z-45 bg-black/40 backdrop-blur-[1px] lg:hidden"
          onClick={() => setMobileMenuOpen(false)}
        />
      )}
      <Sidebar mobileOpen={mobileMenuOpen} onClose={() => setMobileMenuOpen(false)} />
      <div className="lg:pl-(--studio-sidebar-width) min-h-screen flex flex-col">
        <Header
          mobileMenuOpen={mobileMenuOpen}
          onOpenMobileMenu={() => setMobileMenuOpen((v) => !v)}
        />
        <main className="w-full pt-16 bg-surface flex-1">{children}</main>
      </div>
    </div>
  );
}
