import type { AttackTarget, ObjectId, UnblockedAttackPreview } from "../../adapter/types.ts";
import { attackTargetKey } from "../../utils/combat.ts";

export interface AttackTotals {
  attackers: number;
  damage: number;
  lifeLoss: number;
}

/**
 * Per-target totals over the player's unsubmitted draft, keyed by {@link attackTargetKey}. Each
 * attacker's damage and life loss is the engine's unblocked projection (CR 510.1a +
 * CR 702.4b + CR 120.3a/b); blockers and later game actions still determine
 * the actual combat result.
 *
 * `assignments` may still name creatures that are no longer selected: only `selected` counts. An
 * attacker without a target yet (absent or `null`) is in no total.
 */
export function attackTotals(
  selected: readonly ObjectId[],
  assignments: ReadonlyMap<ObjectId, AttackTarget | null>,
  previews: Readonly<Record<string, UnblockedAttackPreview>> | undefined,
): Map<string, AttackTotals> {
  const totals = new Map<string, AttackTotals>();
  for (const attackerId of selected) {
    const target = assignments.get(attackerId);
    if (target == null) continue;
    const key = attackTargetKey(target);
    const preview = previews?.[String(attackerId)];
    const lifeLoss = preview?.life_loss_by_target?.[key];
    const current = totals.get(key) ?? { attackers: 0, damage: 0, lifeLoss: 0 };
    totals.set(key, {
      attackers: current.attackers + 1,
      damage: current.damage + (preview?.damage ?? 0),
      lifeLoss: current.lifeLoss + (lifeLoss ?? 0),
    });
  }
  return totals;
}
