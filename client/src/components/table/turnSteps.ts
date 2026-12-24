import { useTranslation } from "react-i18next";

import type { Phase } from "../../adapter/types.ts";
import { usePlayerId } from "../../hooks/usePlayerId.ts";
import { useGameStore } from "../../stores/gameStore.ts";
import { useSeatNames } from "./seatNames.ts";

export type StepName = "untap" | "upkeep" | "draw" | "main1" | "attack" | "block" | "damage" | "main2" | "end";

export interface Step {
  name: StepName;
  /** The engine's steps that this one stands for. A stop is set in the first. */
  phases: readonly [Phase, ...Phase[]];
}

/** The steps of a turn as the table view counts them. */
export const STEPS: readonly Step[] = [
  { name: "untap", phases: ["Untap"] },
  { name: "upkeep", phases: ["Upkeep"] },
  { name: "draw", phases: ["Draw"] },
  { name: "main1", phases: ["PreCombatMain"] },
  { name: "attack", phases: ["DeclareAttackers", "BeginCombat"] },
  { name: "block", phases: ["DeclareBlockers"] },
  { name: "damage", phases: ["CombatDamage", "EndCombat"] },
  { name: "main2", phases: ["PostCombatMain"] },
  { name: "end", phases: ["End", "Cleanup"] },
];

/** The engine names whose turn it is from the first turn on, not during the opening hands. */
export const useGameBegun = (): boolean => useGameStore((s) => s.gameState?.derived?.turn !== undefined);

/** Whose turn it is: "Your turn 9", "Opponent 1's turn", or that the first is still to come. */
export function useTurnText(): string {
  const { t } = useTranslation("game");
  const me = usePlayerId();
  const nameOf = useSeatNames();
  const begun = useGameBegun();
  const active = useGameStore((s) => s.gameState?.active_player ?? me);
  // The player's own turns: the game's turn number counts the opponents' too.
  const ownTurn = useGameStore((s) => s.gameState?.players[me]?.turns_taken ?? 0);
  if (!begun) return t("solo.table.turn.none");
  return active === me
    ? t("solo.table.turn.yours", { turn: ownTurn })
    : t("solo.table.turn.opponents", { name: nameOf(active) });
}
