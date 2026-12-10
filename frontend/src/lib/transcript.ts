import type { Clip } from "./api";
import type { TranscriptLine } from "./desktop-api";

/** 75 → "1:15", 3725 → "1:02:05". */
export function clock(seconds: number): string {
  const total = Math.max(0, Math.floor(seconds));
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = String(total % 60).padStart(2, "0");
  return h > 0 ? `${h}:${String(m).padStart(2, "0")}:${s}` : `${m}:${s}`;
}

/** Lines that overlap the clip, so a clip starting mid-sentence still marks that sentence. */
export function inClip(line: TranscriptLine, clip: Clip | null): boolean {
  return !!clip && line.end > clip.start + 0.05 && line.start < clip.end - 0.05;
}
