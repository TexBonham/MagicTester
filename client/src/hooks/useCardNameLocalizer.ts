import { useCallback } from "react";

import { useCardLocale } from "./useCardLocale.ts";

/**
 * Printed card names in the player's language, for a list of cards (`useLocalizedCardContent` reads
 * one card). A name without a translation, or before the translations have arrived, stays as it is.
 */
export function useCardNameLocalizer(): (name: string) => string {
  const faces = useCardLocale();
  return useCallback((name: string) => faces?.get(name.toLowerCase())?.name || name, [faces]);
}
