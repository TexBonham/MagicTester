import { useEffect, useState } from "react";

import { ensureCardLocale, type LocalizedFace } from "../services/engineRuntime.ts";
import { usePreferencesStore } from "../stores/preferencesStore.ts";

/**
 * The printed cards in the player's language, by lower-case English name. `null` in English, before
 * they have arrived, and while nothing is `wanted` of them, which then loads nothing.
 */
export function useCardLocale(wanted = true): ReadonlyMap<string, LocalizedFace> | null {
  const language = usePreferencesStore((s) => s.language);
  const [loaded, setLoaded] = useState<{
    language: string;
    faces: ReadonlyMap<string, LocalizedFace>;
  } | null>(null);

  useEffect(() => {
    if (!wanted || language === "en") return;
    let cancelled = false;
    void ensureCardLocale(language).then((faces) => {
      if (!cancelled) setLoaded({ language, faces });
    });
    return () => { cancelled = true; };
  }, [language, wanted]);

  // Another language must never briefly show the previous one's texts.
  return wanted && language !== "en" && loaded?.language === language ? loaded.faces : null;
}
