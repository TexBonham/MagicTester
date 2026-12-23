import type { ObjectId } from "../adapter/types";
import { useGameStore } from "../stores/gameStore";
import { useUiStore } from "../stores/uiStore";

/**
 * Open the card report that this game has. Solo practice keeps its reports on this computer, and its
 * dialog can start from a card. Every other game sends them to the project, from a picker.
 */
export function openCardReport(objectId?: ObjectId): void {
  const { openWrongCardDialog, openCardReportDialog } = useUiStore.getState();
  if (useGameStore.getState().soloPractice) openWrongCardDialog(objectId);
  else openCardReportDialog();
}
