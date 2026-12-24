import { useCallback } from "react";
import { useTranslation } from "react-i18next";
import { useShallow } from "zustand/react/shallow";

import type { PlayerId } from "../../adapter/types.ts";
import { usePlayerId } from "../../hooks/usePlayerId.ts";
import { useGameStore } from "../../stores/gameStore.ts";
import { getAllOpponentIds } from "../../viewmodel/gameStateView.ts";

/**
 * What the table view calls a player: "You", or "Opponent 1" and so on, in the order of play after you. The classic
 * board names players by their commander, which is the same card for every opponent in solo practice.
 */
export function useSeatNames(): (playerId: PlayerId) => string {
  const { t } = useTranslation("game");
  const me = usePlayerId();
  // Those who are out keep their number.
  const opponents = useGameStore(useShallow((s) => getAllOpponentIds(s.gameState, me)));
  return useCallback(
    (playerId) => playerId === me
      ? t("solo.table.you")
      : t("solo.table.opponent", { number: opponents.indexOf(playerId) + 1 }),
    [me, opponents, t],
  );
}
