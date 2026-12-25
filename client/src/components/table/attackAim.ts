import { useMemo } from "react";

import type { AttackTarget } from "../../adapter/types.ts";
import { useCanActForWaitingState, usePlayerId } from "../../hooks/usePlayerId.ts";
import { useGameStore } from "../../stores/gameStore.ts";
import { useUiStore } from "../../stores/uiStore.ts";
import { attackTargetKey } from "../../utils/combat.ts";
import { getAllOpponentIds } from "../../viewmodel/gameStateView.ts";

/** What the engine lets the player attack in the declaration that is open now, and nothing at any other time. */
export function useAttackTargets(): readonly AttackTarget[] {
  const canAct = useCanActForWaitingState();
  const offered = useGameStore((s) =>
    s.waitingFor?.type === "DeclareAttackers" ? s.waitingFor.data.valid_attack_targets : undefined);
  return canAct && offered ? offered : NO_TARGETS;
}
const NO_TARGETS: readonly AttackTarget[] = [];

/**
 * Where the next attackers go: to the target that the player picked, else to the first opponent in the order of play
 * whom the engine offers. Null while the player declares no attack.
 */
export function useAttackAim(): AttackTarget | null {
  const offered = useAttackTargets();
  const picked = useUiStore((s) => s.attackAim);
  const me = usePlayerId();
  const gameState = useGameStore((s) => s.gameState);
  return useMemo(() => {
    const byKey = new Map(offered.map((target) => [attackTargetKey(target), target]));
    if (picked && byKey.has(attackTargetKey(picked))) return picked;
    for (const id of getAllOpponentIds(gameState, me)) {
      const player = byKey.get(attackTargetKey({ type: "Player", data: id }));
      if (player) return player;
    }
    return offered[0] ?? null;
  }, [gameState, me, offered, picked]);
}
