/** Pure helpers for the desktop publish dialog. */
import type { Clip } from "./api";

/** Post text suggestion: the clip title, then its hashtags. */
export function defaultPostText(clip: Clip): string {
  const tags = (clip.hashtags ?? [])
    .map((h) => h.trim())
    .filter(Boolean)
    .map((h) => (h.startsWith("#") ? h : `#${h}`));
  return tags.length ? `${clip.title}\n\n${tags.join(" ")}` : clip.title;
}

/** `<input type="datetime-local">` value → ISO 8601 UTC, or null when empty/invalid. */
export function localToIso(value: string): string | null {
  if (!value) return null;
  const date = new Date(value);
  return Number.isNaN(date.getTime()) ? null : date.toISOString();
}
