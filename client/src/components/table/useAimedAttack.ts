import { useCallback, useLayoutEffect, useMemo } from "react";

import type { AttackTarget, ObjectId } from "../../adapter/types.ts";
import { offeredAttackers } from "../../game/board/offeredAttackers.ts";
import { attackTotals, type AttackTotals } from "../../game/decision/attackTotals.ts";
import { usePlayerId } from "../../hooks/usePlayerId.ts";
import { useGameStore } from "../../stores/gameStore.ts";
import { useUiStore } from "../../stores/uiStore.ts";
import { type AttackAssignments, attackTargetKey, attackTargetsForAttacker } from "../../utils/combat.ts";
import { useAttackAim, useAttackTargets } from "./attackAim.ts";

export interface AimedAttack {
  aim: AttackTarget | null;
  /** What each selected creature attacks; null while it may not attack what is aimed at and nothing else was chosen. */
  assignments: AttackAssignments;
  /** Those that attack nothing yet: another target has to be aimed at. */
  withoutTarget: readonly ObjectId[];
  /** Those that can attack nothing at all. The engine lists them among the possible attackers all the same. */
  unable: readonly ObjectId[];
  /** What the attack sends to each target (`attackTargetKey`), by the engine's figures. */
  totals: ReadonlyMap<string, AttackTotals>;
  /** The creatures that stay back join, against what is aimed at. When none stays back, all that can go there do. Those
   *  that can attack nothing are left out. Null while that is true of all. */
  sendEverything: (() => void) | null;
}

/**
 * The attack that is being declared, with a target for every creature. One that was selected without a target, on the
 * classic board for example, gets what is aimed at now, if it can attack that.
 */
export function useAimedAttack(attackers: readonly ObjectId[]): AimedAttack {
  const aim = useAttackAim();
  const targets = useAttackTargets();
  const byAttacker = useGameStore((s) =>
    s.waitingFor?.type === "DeclareAttackers" ? s.waitingFor.data.valid_attack_targets_by_attacker : undefined);
  const me = usePlayerId();
  const able = useGameStore((s) => offeredAttackers(s.gameState, s.waitingFor, me));
  const chosen = useUiStore((s) => s.attackTargetAssignments);
  const aimAttackers = useUiStore((s) => s.aimAttackers);
  const selectAllAttackers = useUiStore((s) => s.selectAllAttackers);
  const previews = useGameStore((s) => s.gameState?.derived?.unblocked_attack_previews);

  const targetsOf = useCallback((id: ObjectId) => attackTargetsForAttacker(id, byAttacker, [...targets]), [byAttacker, targets]);
  const hasTarget = (id: ObjectId) => targetsOf(id).length > 0;
  const reaches = useCallback(
    (id: ObjectId) => aim !== null && targetsOf(id).some((target) => attackTargetKey(target) === attackTargetKey(aim)),
    [aim, targetsOf],
  );
  const { assignments, unspoken } = useMemo(() => {
    const unspoken = attackers.filter((id) => chosen.get(id) == null && reaches(id));
    const assignments = new Map<ObjectId, AttackTarget | null>(attackers.map((id) => [id, chosen.get(id) ?? null]));
    for (const id of unspoken) assignments.set(id, aim);
    return { assignments, unspoken };
  }, [aim, attackers, chosen, reaches]);

  // The cards say whom they attack, so what is filled in here is written down like a click on them.
  useLayoutEffect(() => {
    if (aim !== null && unspoken.length > 0) aimAttackers(unspoken, aim);
  }, [aim, aimAttackers, unspoken]);

  const idle = attackers.filter((id) => assignments.get(id) == null);
  const sendEverything = () => {
    const attacking = attackers.filter(hasTarget), sent = new Set(attacking);
    const staying = able.filter((id) => !sent.has(id) && hasTarget(id));
    selectAllAttackers([...attacking, ...staying]);
    if (aim !== null) aimAttackers((staying.length > 0 ? staying : attacking).filter(reaches), aim);
  };
  return {
    aim,
    assignments,
    withoutTarget: idle.filter(hasTarget),
    unable: idle.filter((id) => !hasTarget(id)),
    totals: useMemo(() => attackTotals(attackers, assignments, previews), [assignments, attackers, previews]),
    sendEverything: able.some(hasTarget) ? sendEverything : null,
  };
}
