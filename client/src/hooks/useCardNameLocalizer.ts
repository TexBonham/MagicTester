import { useCallback, useEffect, useState } from "react";

import { ensureCardLocale, type LocalizedFace } from "../services/engineRuntime.ts";
import { usePreferencesStore } from "../stores/preferencesStore.ts";

/**
 * Printed card names in the player's language, for a list of cards (`useLocalizedCardContent` reads
 * one card). A name without a translation, or before the translations have arrived, stays as it is.
 */
export function useCardNameLocalizer(): (name: string) => string {
  const language = usePreferencesStore((s) => s.language);
  const [locale, setLocale] = useState<{
    language: string;
    faces: ReadonlyMap<string, LocalizedFace>;
  } | null>(null);

  useEffect(() => {
    if (language === "en") return;
    let cancelled = false;
    void ensureCardLocale(language).then((faces) => {
      if (!cancelled) setLocale({ language, faces });
    });
    return () => { cancelled = true; };
  }, [language]);

  // Another language must never briefly show the previous one's names.
  const faces = locale?.language === language ? locale.faces : null;
  return useCallback((name: string) => faces?.get(name.toLowerCase())?.name || name, [faces]);
}
