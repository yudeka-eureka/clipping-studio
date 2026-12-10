/** Section card shared by the desktop Settings sections. */
import type { ReactNode } from "react";

export function Section({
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
