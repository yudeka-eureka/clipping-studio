/** Class names and helpers shared by the desktop Settings sections and dialogs. */
export const SELECT =
  "h-10 w-full rounded-lg bg-surface-container-lowest px-3 text-body-md text-on-surface ring-1 ring-outline-variant focus:outline-none focus:ring-2 focus:ring-primary disabled:opacity-50";
export const INPUT = SELECT;
export const BTN_TONAL =
  "inline-flex items-center gap-1.5 rounded-full bg-surface-container-high px-3.5 py-1.5 text-label-md font-medium text-on-surface hover:bg-surface-container-highest disabled:opacity-50 cursor-pointer disabled:cursor-not-allowed";
export const BTN_PRIMARY =
  "inline-flex items-center gap-1.5 rounded-full bg-primary px-3.5 py-1.5 text-label-md font-medium text-on-primary hover:bg-primary/90 disabled:opacity-50 cursor-pointer disabled:cursor-not-allowed";

export function errorText(err: unknown) {
  return err instanceof Error ? err.message : String(err);
}
