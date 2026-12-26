import { useMediaQuery } from "../../hooks/useMediaQuery.ts";
import { useGameStore } from "../../stores/gameStore.ts";
import { usePreferencesStore, type SoloView } from "../../stores/preferencesStore.ts";

/** The smallest window that the table view fits in. */
const TABLE_ROOM = "(min-width: 1180px) and (min-height: 640px)";

/** Whether the window has room for the table view. */
export function useTableFits(): boolean {
  return useMediaQuery(TABLE_ROOM);
}

/** Whether the view on screen is the player's to choose: in solo games only, and not in a small window. */
function useCanChooseView(): boolean {
  const soloPractice = useGameStore((s) => s.soloPractice);
  return useTableFits() && soloPractice;
}

/** The view on screen: the player's choice for solo games, and the classic board for any other game or a small window. */
export function useSoloView(): SoloView {
  const chosen = usePreferencesStore((s) => s.soloView);
  return useCanChooseView() ? chosen : "classic";
}

/** The change to the other view, or null where the player's choice makes no difference now. */
export function useSoloViewSwitch(): { to: SoloView; switchView: () => void } | null {
  const view = useSoloView();
  const setSoloView = usePreferencesStore((s) => s.setSoloView);
  if (!useCanChooseView()) return null;
  const to = view === "table" ? "classic" : "table";
  return { to, switchView: () => setSoloView(to) };
}
