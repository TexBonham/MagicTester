import { useTranslation } from "react-i18next";

import type { DecisionButton } from "../../game/decision/decisionButton.ts";
import { undoLastAction } from "../../game/dispatch.ts";
import { canUndo, hasUndoableHistory, useGameStore } from "../../stores/gameStore.ts";

export type UndoAction = DecisionButton & { action: "undo" };

/** Taking back the last action; null while there is none that can be. */
export function useUndo(): UndoAction | null {
  const { t } = useTranslation("game");
  const offered = useGameStore(hasUndoableHistory);
  const ready = useGameStore((s) => canUndo(s));
  return offered ? { action: "undo", label: t("board.undo"), disabled: !ready, press: () => void undoLastAction() } : null;
}
