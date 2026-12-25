import { useMemo } from "react";

import type { GameState, ObjectId, PlayerId } from "../../adapter/types.ts";
import { useCanActForWaitingState } from "../../hooks/usePlayerId.ts";
import { useGameStore } from "../../stores/gameStore.ts";
import { delveActionsForObject } from "../../viewmodel/cardActionChoice.ts";
import { getBoardChoiceView, getPlayerZoneIds, getWaitingForObjectChoiceIds } from "../../viewmodel/gameStateView.ts";

const NONE: ReadonlySet<ObjectId> = new Set();

/**
 * Every card that the open choice can take, whoever controls it and wherever it lies: targets, cards to sacrifice or
 * tap, attackers to block, and cards that pay for a spell from the graveyard. Empty while the player chooses nothing.
 */
export function useChoosableIds(): ReadonlySet<ObjectId> {
  const canAct = useCanActForWaitingState();
  const waitingFor = useGameStore((s) => s.waitingFor);
  const objects = useGameStore((s) => s.gameState?.objects);
  const allowsCancel = useGameStore((s) => s.gameState?.allows_cancel_cast);
  const legalActionsByObject = useGameStore((s) => s.legalActionsByObject);
  return useMemo(() => {
    if (!canAct || !waitingFor || !objects) return NONE;
    const ids = new Set(getWaitingForObjectChoiceIds(waitingFor));
    for (const id of getBoardChoiceView(waitingFor, objects, allowsCancel)?.objectIds ?? []) ids.add(id);
    switch (waitingFor.type) {
      case "EquipTarget":
        for (const id of waitingFor.data.valid_targets) ids.add(id);
        break;
      case "DeclareBlockers":
        for (const attackers of Object.values(waitingFor.data.valid_block_targets)) {
          for (const id of attackers) ids.add(id);
        }
        break;
      case "ManaPayment":
        for (const key of Object.keys(legalActionsByObject)) {
          const object = objects[Number(key)];
          if (object && delveActionsForObject(waitingFor, legalActionsByObject, object).length > 0) ids.add(object.id);
        }
        break;
    }
    return ids;
  }, [allowsCancel, canAct, legalActionsByObject, objects, waitingFor]);
}

export const ZONES = ["library", "graveyard", "exile"] as const;
export type TableZone = (typeof ZONES)[number];

/** The zones of a player that hold a card to choose. */
export function offeringZones(gameState: GameState | null, choosable: ReadonlySet<ObjectId>, playerId: PlayerId): TableZone[] {
  return choosable.size === 0 ? [] : ZONES.filter((zone) => getPlayerZoneIds(gameState, zone, playerId).some((id) => choosable.has(id)));
}
