import { useCallback, useLayoutEffect } from "react";
import { useTranslation } from "react-i18next";
import { useShallow } from "zustand/react/shallow";

import type { PlayerId } from "../../adapter/types.ts";
import { usePlayerId } from "../../hooks/usePlayerId.ts";
import { useGameStore } from "../../stores/gameStore.ts";
import { useMultiplayerStore } from "../../stores/multiplayerStore.ts";
import { getAllOpponentIds } from "../../viewmodel/gameStateView.ts";

/**
 * What the table view calls a player: "You", or "Opponent 1" and so on, in the order of play after you. The classic
 * board names players by their commander, which is the same card for every opponent in solo practice. Short is "Opp. 1",
 * for a card with little room.
 */
export function useSeatNames(length: "full" | "short" = "full"): (playerId: PlayerId) => string {
  const { t } = useTranslation("game");
  const me = usePlayerId();
  // Those who are out keep their number.
  const opponents = useGameStore(useShallow((s) => getAllOpponentIds(s.gameState, me)));
  return useCallback(
    (playerId) => playerId === me
      ? t("player.you")
      : t(length === "full" ? "solo.table.opponent" : "solo.table.opponentShort", { number: opponents.indexOf(playerId) + 1 }),
    [length, me, opponents, t],
  );
}

/** While the table is shown, the page's prompts and everything else call the players what the table calls them. */
export function usePublishSeatNames(): void {
  const nameOf = useSeatNames();
  const seats = useGameStore(useShallow((s) => s.gameState?.players.map(({ id }) => id) ?? []));
  useLayoutEffect(() => {
    const { setState } = useMultiplayerStore;
    setState({ viewNames: new Map(seats.map((id) => [id, nameOf(id)])) });
    return () => { setState({ viewNames: null }); };
  }, [nameOf, seats]);
}
