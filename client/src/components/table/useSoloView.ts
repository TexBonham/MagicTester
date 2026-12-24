import { useMediaQuery } from "../../hooks/useMediaQuery.ts";
import { useGameStore } from "../../stores/gameStore.ts";
import { usePreferencesStore, type SoloView } from "../../stores/preferencesStore.ts";

/** The smallest window that the table view fits in. */
const TABLE_ROOM = "(min-width: 1180px) and (min-height: 640px)";

/** The view on screen: the player's choice for solo games, and the classic board for any other game or a small window. */
export function useSoloView(): SoloView {
  const soloPractice = useGameStore((s) => s.soloPractice);
  const chosen = usePreferencesStore((s) => s.soloView);
  const fits = useMediaQuery(TABLE_ROOM);
  return soloPractice && fits ? chosen : "classic";
}

/** The change to the other view, or null where the player's choice makes no difference now. */
export function useSoloViewSwitch(): { to: SoloView; switchView: () => void } | null {
  const soloPractice = useGameStore((s) => s.soloPractice);
  const chosen = usePreferencesStore((s) => s.soloView);
  const setSoloView = usePreferencesStore((s) => s.setSoloView);
  const fits = useMediaQuery(TABLE_ROOM);
  if (!soloPractice || !fits) return null;
  const to = chosen === "table" ? "classic" : "table";
  return { to, switchView: () => setSoloView(to) };
}
