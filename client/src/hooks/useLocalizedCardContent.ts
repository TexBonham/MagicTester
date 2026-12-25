import type { LocalizedFace } from "../services/engineRuntime.ts";
import { useCardLocale } from "./useCardLocale.ts";

/** Official printed content for display only. Never identifies or translates
 * an individual runtime ability: the sidecar contains the whole card text. */
export function useLocalizedCardContent(name: string | null): LocalizedFace | null {
  const faces = useCardLocale(Boolean(name));
  return name ? faces?.get(name.toLowerCase()) ?? null : null;
}
