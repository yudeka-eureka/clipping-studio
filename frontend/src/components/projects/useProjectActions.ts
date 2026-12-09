import { useNavigate } from "@tanstack/react-router";
import { useMemo } from "react";
import { toast } from "sonner";

import { apiJobs, type Job } from "@/lib/api";
import { useAuth } from "@/lib/auth-context";
import { useI18n } from "@/lib/i18n";
import { useJobs } from "@/lib/jobs-context";
import { isTauri } from "@/lib/runtime";
import { buildSelectedAiHeaders } from "@/lib/settings";

export interface ProjectActions {
  desktop: boolean;
  open: (job: Job) => void;
  togglePin: (job: Job, pinned: boolean) => Promise<void>;
  retry: (job: Job) => void;
  download: (job: Job) => Promise<void>;
  openFolder: (job: Job) => Promise<void>;
  stop: (job: Job) => Promise<void>;
  remove: (job: Job) => Promise<void>;
}

function messageOf(err: unknown, fallback: string): string {
  return err instanceof Error && err.message ? err.message : fallback;
}

/** Project-level actions shared by gallery cards, list rows and the project page. */
export function useProjectActions(): ProjectActions {
  const { t } = useI18n();
  const navigate = useNavigate();
  const { requireAuth } = useAuth();
  const { retryJob, deleteJob, setPinned, cancelJob } = useJobs();
  const desktop = isTauri();

  return useMemo<ProjectActions>(() => {
    const fail = (err: unknown) => toast.error(messageOf(err, t.common.error));
    return {
      desktop,
      open: (job) => navigate({ to: "/app/clips/$id", params: { id: job.id } }),
      togglePin: async (job, pinned) => {
        try {
          await setPinned(job.id, !pinned);
        } catch (err) {
          fail(err);
        }
      },
      retry: (job) => {
        const run = async () => {
          try {
            await retryJob(job.id, desktop ? undefined : buildSelectedAiHeaders());
            toast.success(t.gallery.retryStarted);
          } catch (err) {
            fail(err);
          }
        };
        if (requireAuth(() => void run())) void run();
      },
      download: async (job) => {
        try {
          const saved = await apiJobs.exportAll(job.id, job.name);
          if (saved && desktop) toast.success(t.gallery.exportDone);
        } catch (err) {
          fail(err);
        }
      },
      openFolder: async (job) => {
        try {
          await apiJobs.openFolder(job.id);
        } catch (err) {
          fail(err);
        }
      },
      stop: async (job) => {
        try {
          await cancelJob(job.id);
          toast.success(t.gallery.stopped);
        } catch (err) {
          fail(err);
        }
      },
      remove: async (job) => {
        try {
          await deleteJob(job.id);
          toast.success(t.gallery.deleted);
        } catch (err) {
          fail(err);
        }
      },
    };
  }, [t, navigate, requireAuth, retryJob, deleteJob, setPinned, cancelJob, desktop]);
}
