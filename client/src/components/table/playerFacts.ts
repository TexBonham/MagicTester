import { useMemo } from "react";
import { useTranslation } from "react-i18next";

import type { PlayerId } from "../../adapter/types.ts";
import { usePlayerDesignations } from "../../hooks/usePlayerDesignations.ts";
import { useGameStore } from "../../stores/gameStore.ts";
import { commanderDamageEntriesFor } from "../../viewmodel/commanderColumn.ts";

/** A commander without its title: "Omnath" for "Omnath, Locus of Mana". */
export function shortName(cardName: string): string {
  return cardName.split(",")[0].split(" //")[0];
}

/**
 * What else a game can turn on, in words: commander damage taken, counters on the player, and what the player holds.
 * Empty in most games. The classic board has a badge for each.
 */
export function usePlayerFacts(playerId: PlayerId): readonly string[] {
  const { t } = useTranslation("game");
  const gameState = useGameStore((s) => s.gameState);
  const { isMonarch, hasInitiative, hasCityBlessing, energy } = usePlayerDesignations(playerId);
  return useMemo(() => {
    if (!gameState) return [];
    const player = gameState.players[playerId];
    const counters = [
      ["badges.poisonAriaLabel", player?.poison_counters],
      ["badges.energyAriaLabel", energy],
      ["badges.experienceAriaLabel", player?.player_counters?.Experience],
      ["badges.radAriaLabel", player?.player_counters?.Rad],
    ] as const;
    return [
      ...commanderDamageEntriesFor(gameState, playerId).flatMap(({ views }) => views.map((view) =>
        t("solo.table.commanderDamage", {
          count: view.damage,
          commander: shortName(gameState.objects[view.commander]?.name ?? ""),
        }))),
      ...counters.flatMap(([key, count]) => (count ? [t(key, { count })] : [])),
      ...(player?.speed ? [t("badges.speedAriaLabel", { value: player.speed })] : []),
      ...(isMonarch ? [t("badges.monarch")] : []),
      ...(hasInitiative ? [t("badges.initiative")] : []),
      ...(hasCityBlessing ? [t("badges.cityBlessing")] : []),
    ];
  }, [energy, gameState, hasCityBlessing, hasInitiative, isMonarch, playerId, t]);
}
