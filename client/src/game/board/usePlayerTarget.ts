import { useMemo } from "react";

import type { PlayerId } from "../../adapter/types.ts";
import { useGameDispatch } from "../../hooks/useGameDispatch.ts";
import { useCanActForWaitingState } from "../../hooks/usePlayerId.ts";
import { useGameStore } from "../../stores/gameStore.ts";
import { getWaitingForPlayerChoiceIds } from "../../viewmodel/gameStateView.ts";

/**
 * The click on a player: chooses that player as the target, or null while the
 * engine does not offer that player to this client.
 *
 * CR 115.1: `getWaitingForPlayerChoiceIds` is the single WaitingFor ->
 * choosable-PlayerId authority, so a new player-targetable prompt lights every
 * seat up without a per-variant branch here. `useCanActForWaitingState` resolves
 * the REAL seat (may this client answer?); `playerId` is the RENDERED seat (did
 * the engine name it?). CR 724: under a turn-control effect these are different
 * players, and both questions still have to be answered.
 */
export function usePlayerTarget(playerId: PlayerId): { choose(): void } | null {
  const waitingFor = useGameStore((s) => s.waitingFor);
  const dispatch = useGameDispatch();
  const canActForWaitingState = useCanActForWaitingState();
  const offered = canActForWaitingState && getWaitingForPlayerChoiceIds(waitingFor).includes(playerId);

  return useMemo(
    () =>
      offered
        ? { choose: () => void dispatch({ type: "ChooseTarget", data: { target: { Player: playerId } } }) }
        : null,
    [dispatch, offered, playerId],
  );
}
