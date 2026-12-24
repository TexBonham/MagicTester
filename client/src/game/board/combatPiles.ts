import { useMemo } from "react";

import type { AttackTarget, ObjectId } from "../../adapter/types.ts";
import { useBoardInteractionState } from "../../components/board/BoardInteractionContext.tsx";
import { useGameStore } from "../../stores/gameStore.ts";
import { useUiStore } from "../../stores/uiStore.ts";
import { attackTargetKey } from "../../utils/combat.ts";
import type { GroupedPermanent } from "../../viewmodel/battlefieldProps.ts";

/** Each creature that attacks, or is picked to, and what it attacks; null while that is open. */
export type AttackAssignments = ReadonlyMap<ObjectId, AttackTarget | null>;

/** The attack as it stands: declared by the engine, or picked so far by the player. */
export function useAttackAssignments(): AttackAssignments {
  const { committedAttackerIds } = useBoardInteractionState();
  const combatMode = useUiStore((s) => s.combatMode);
  const selectedAttackers = useUiStore((s) => s.selectedAttackers);
  const attackTargetAssignments = useUiStore((s) => s.attackTargetAssignments);
  // CR 506.4c: committed targets come from the engine's live map; an attacker
  // whose planeswalker or battle left combat has no entry and must not fall
  // back to its stale declaration target.
  const derivedAttackTargets = useGameStore((s) => s.gameState?.derived?.attack_targets);

  return useMemo(() => {
    const assignments = new Map<ObjectId, AttackTarget | null>();
    for (const id of committedAttackerIds) {
      assignments.set(id, derivedAttackTargets?.[String(id)] ?? null);
    }
    if (combatMode === "attackers") {
      for (const id of selectedAttackers) {
        if (!committedAttackerIds.has(id)) assignments.set(id, attackTargetAssignments.get(id) ?? null);
      }
    }
    return assignments;
  }, [attackTargetAssignments, combatMode, committedAttackerIds, derivedAttackTargets, selectedAttackers]);
}

/**
 * Splits every pile whose members do not all belong to the same part. The parts take the pile's place, each in the
 * order of its members; a pile that is all one part stays the same object.
 */
export function splitPiles(
  groups: readonly GroupedPermanent[],
  partOf: (id: ObjectId) => string,
): GroupedPermanent[] {
  return groups.flatMap((group) => {
    const parts = new Map<string, ObjectId[]>();
    for (const id of group.ids) {
      const part = partOf(id);
      const members = parts.get(part);
      if (members) members.push(id);
      else parts.set(part, [id]);
    }
    if (parts.size <= 1) return [group];
    return Array.from(parts.values(), (ids) => ({
      ...group,
      ids,
      count: ids.length,
      representative: { ...group.representative, id: ids[0] },
    }));
  });
}

/** Splits every pile whose members do not all do the same in the attack: some stay back, or they attack different targets. */
export function splitCombatPiles(
  groups: readonly GroupedPermanent[],
  assignments: AttackAssignments,
): GroupedPermanent[] {
  return splitPiles(groups, (id) => {
    const target = assignments.get(id);
    return target === undefined ? "stays" : target === null ? "open" : attackTargetKey(target);
  });
}
