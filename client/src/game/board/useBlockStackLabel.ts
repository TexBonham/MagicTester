import { useCallback, useMemo } from "react";
import { useTranslation } from "react-i18next";

import type { ObjectId } from "../../adapter/types.ts";
import { useGameStore } from "../../stores/gameStore.ts";
import type { BlockTargetStack } from "../../utils/combat.ts";

/** Says what sets a stack of attackers apart for the picked blocker: "You · Band 1 · Must be blocked". */
export function useBlockStackLabel(): (stack: BlockTargetStack) => string {
  const { t } = useTranslation("game");
  const objects = useGameStore((s) => s.gameState?.objects);
  const combatAttackers = useGameStore((s) => s.gameState?.combat?.attackers);

  // CR 702.22c: label bands by a stable 1-based ordinal over the distinct
  // band ids across every attacker in the current combat (ascending) — not
  // just this picker's own stacks — so a band keeps the same number across
  // different pending blockers and different piles instead of renumbering
  // per picker.
  const bandOrdinals = useMemo(() => {
    const distinctBandIds = Array.from(
      new Set(
        (combatAttackers ?? [])
          .map((attacker) => attacker.band_id ?? null)
          .filter((id): id is number => id !== null),
      ),
    ).sort((a, b) => a - b);
    return new Map(distinctBandIds.map((id, index) => [id, index + 1]));
  }, [combatAttackers]);

  return useCallback((stack) => {
    const nameOf = (id: ObjectId) => objects?.[id]?.name ?? t("attackTargetPicker.objectFallback", { id });
    const targetName = nameOf(stack.attackTarget.data);
    // Every candidate comes from `valid_block_targets[pendingBlocker]`,
    // which `usePilePicker` only offers for the local player's own prompt —
    // so a Player target here is always this defender. No other-player name
    // fallback.
    const targetLabel =
      stack.attackTarget.type === "Player"
        ? t("attackTargetPicker.you")
        : stack.attackTarget.type === "Planeswalker"
          ? t("attackTargetPicker.planeswalkerTarget", { name: targetName })
          : t("attackTargetPicker.battleTarget", { name: targetName });

    const labelParts = [targetLabel];
    if (stack.bandId !== null) {
      labelParts.push(t("combat.bandBadge", { n: bandOrdinals.get(stack.bandId) }));
    }
    if (stack.mustBlock) labelParts.push(t("combat.mustBlockBadge"));
    if (stack.mustBeBlocked) labelParts.push(t("combat.mustBeBlockedBadge"));
    if (stack.minBlockers > 0) {
      labelParts.push(t("combat.blockNeedsBadge", { required: stack.minBlockers }));
    }
    if (stack.otherBlockerIds.length > 0) {
      labelParts.push(t("permanent.blockedBy", { names: stack.otherBlockerIds.map(nameOf).join(", ") }));
    }
    // Without a band, no direct selection means this attacker is
    // unblocked. A banded attacker may be blocked through a band-mate,
    // which this direct-selection picker deliberately does not derive.
    if (
      stack.bandId === null &&
      stack.assignedIds.length === 0 &&
      stack.otherBlockerIds.length === 0
    ) {
      labelParts.push(t("permanent.unblocked"));
    }
    return labelParts.join(" · ");
  }, [bandOrdinals, objects, t]);
}
