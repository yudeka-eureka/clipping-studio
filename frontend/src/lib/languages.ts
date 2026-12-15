/** whisper.cpp codes that differ from the ISO 639 code browsers know. */
const ISO: Record<string, string> = { jw: "jv" };

const namers = new Map<string, Intl.DisplayNames | null>();

function namer(locale: string): Intl.DisplayNames | null {
  if (!namers.has(locale)) {
    try {
      namers.set(locale, new Intl.DisplayNames([locale], { type: "language", fallback: "none" }));
    } catch {
      namers.set(locale, null);
    }
  }
  return namers.get(locale) ?? null;
}

/** A whisper language code as a BCP 47 tag, for `lang` attributes. */
export function isoLanguage(code: string): string {
  return ISO[code] ?? code;
}

/**
 * A whisper language code in the UI language ("ja" → "Jepang" / "Japanese"). Falls back to
 * `fallback` (the core's English label), then the code, when the engine has no name for it.
 */
export function languageLabel(code: string, locale: string, fallback?: string): string {
  const iso = ISO[code] ?? code;
  let name: string | undefined;
  try {
    name = namer(locale)?.of(iso);
  } catch {
    name = undefined;
  }
  if (!name || name.toLowerCase() === iso.toLowerCase()) return fallback ?? code;
  return name.charAt(0).toLocaleUpperCase(locale) + name.slice(1);
}
