import { useMemo } from "react";
import { useTranslation } from "react-i18next";

import type { ObjectId, PlayerId } from "../../adapter/types.ts";
import { useCardNameLocalizer } from "../../hooks/useCardNameLocalizer.ts";
import { usePlayerDesignations } from "../../hooks/usePlayerDesignations.ts";
import { useGameStore } from "../../stores/gameStore.ts";
import { commanderDamageEntriesFor } from "../../viewmodel/commanderColumn.ts";
import { CONDITION_LABEL_KEY, pendingSpellLines } from "../../viewmodel/playerBadgeText.ts";

/** A commander without its title: "Omnath" for "Omnath, Locus of Mana". */
export function shortName(cardName: string): string {
  return cardName.split(",")[0].split(" //")[0];
}

/** One thing that counts in the game and is no card, in words. */
export interface GameFact {
  text: string;
  /** What that means, where the words alone don't say it. */
  why?: string;
}

/**
 * What else a game can turn on, about one player: commander damage taken, counters, what the player holds, the room of a
 * dungeon, what the player can't do, and what waits for the player's next spell. Empty in most games. The classic board
 * has a badge for each.
 */
export function usePlayerFacts(playerId: PlayerId): readonly GameFact[] {
  const { t } = useTranslation("game");
  const localizedName = useCardNameLocalizer();
  const gameState = useGameStore((s) => s.gameState);
  const {
    isMonarch, hasInitiative, hasCityBlessing, hasEnduringStory, energy, ringLevel, ringBearerName, dungeonRoom,
    statusConditions, pendingSpellModifiers, pendingSpellReductions,
  } = usePlayerDesignations(playerId);
  return useMemo(() => {
    if (!gameState) return [];
    const player = gameState.players[playerId];
    const counters = [
      ["badges.poisonAriaLabel", player?.poison_counters],
      ["badges.energyAriaLabel", energy],
      ["badges.experienceAriaLabel", player?.player_counters?.Experience],
      ["badges.radAriaLabel", player?.player_counters?.Rad],
    ] as const;
    const from = (source: ObjectId | null | undefined) => {
      const name = source == null ? undefined : gameState.objects[source]?.name;
      return name && t("preview.fromSource", { source: localizedName(name) });
    };
    return [
      ...commanderDamageEntriesFor(gameState, playerId).flatMap(({ views }) => views.map((view) => ({
        text: t("solo.table.commanderDamage", {
          count: view.damage,
          commander: shortName(gameState.objects[view.commander]?.name ?? ""),
        }),
      }))),
      ...counters.flatMap(([key, count]) => (count ? [{ text: t(key, { count }) }] : [])),
      ...(player?.speed ? [{ text: t("badges.speedAriaLabel", { value: player.speed }) }] : []),
      ...(isMonarch ? [{ text: t("badges.monarch"), why: t("badges.monarchTooltip") }] : []),
      ...(hasInitiative ? [{ text: t("badges.initiative"), why: t("badges.initiativeTooltip") }] : []),
      ...(hasCityBlessing ? [{ text: t("badges.cityBlessing"), why: t("badges.cityBlessingTooltip") }] : []),
      ...(hasEnduringStory ? [{ text: t("badges.enduringStory"), why: t("badges.enduringStoryTooltip") }] : []),
      ...(ringLevel > 0 ? [{
        text: t("badges.ringTooltip", { level: ringLevel }),
        why: [
          ringBearerName ? t("badges.ringBearerTooltip", { name: localizedName(ringBearerName) }) : t("badges.noRingBearerTooltip"),
          ...RING_LEVELS.slice(0, ringLevel).map((key) => t(key)),
        ].join("\n"),
      }] : []),
      ...(dungeonRoom ? [{
        text: `${dungeonRoom.dungeon_name}: ${dungeonRoom.room.name}`,
        why: `${t("badges.dungeonRoomTooltip", {
          // The engine counts the rooms from 0, players from 1.
          roomName: dungeonRoom.room.name, room: dungeonRoom.room.index + 1, total: dungeonRoom.room_count,
        })}: ${dungeonRoom.room.text}`,
      }] : []),
      ...statusConditions.map(({ kind, source }) => ({ text: t(CONDITION_LABEL_KEY[kind.type]), why: from(source) })),
      ...pendingSpellLines(t, pendingSpellModifiers, pendingSpellReductions).map((text) => ({ text })),
    ];
  }, [
    dungeonRoom, energy, gameState, hasCityBlessing, hasEnduringStory, hasInitiative, isMonarch, localizedName,
    pendingSpellModifiers, pendingSpellReductions, playerId, ringBearerName, ringLevel, statusConditions, t,
  ]);
}
const RING_LEVELS = ["badges.ringLevel1", "badges.ringLevel2", "badges.ringLevel3", "badges.ringLevel4"] as const;

/** What counts for the whole game: how often a storm spell would be copied, and that the game is only practice by now. */
export function useWholeGameFacts(): readonly GameFact[] {
  const { t } = useTranslation("game");
  const storm = useGameStore((s) => s.gameState?.derived?.storm_count ?? 0);
  const practice = useGameStore((s) => s.soloPractice && s.practiceMarked);
  return [
    ...(storm > 0 ? [{ text: t("storm.copies", { count: storm }), why: t("solo.table.facts.storm") }] : []),
    ...(practice ? [{ text: t("solo.practiceMark.label"), why: t("solo.practiceMark.reason") }] : []),
  ];
}
