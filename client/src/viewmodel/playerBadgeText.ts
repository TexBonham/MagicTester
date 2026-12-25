import type { ParseKeys, TFunction } from "i18next";

import type { NextSpellModifier, PendingNextSpellModifier, PendingSpellCostReduction, PlayerConditionKind } from "../adapter/types.ts";
import { getKeywordDisplayText } from "./keywordProps.ts";

/** What to call each condition that a player is under. Exhaustive, so that a new one of the engine's needs a name here. */
export const CONDITION_LABEL_KEY = {
  CantWin: "badges.condCantWin",
  CantGainLife: "badges.condCantGainLife",
  CantLoseLife: "badges.condCantLoseLife",
  CantPayLifeAsCost: "badges.condCantPayLife",
  CantCastSpells: "badges.condCantCast",
  CantActivateAbilities: "badges.condCantActivate",
  CastOnlyFromZones: "badges.condCastOnlyFromZones",
} as const satisfies Record<PlayerConditionKind["type"], ParseKeys<"game">>;

/** One human-readable line for a pending next-spell modifier. */
function describeNextSpellModifier(
  t: TFunction<"game">,
  modifier: NextSpellModifier,
): string {
  switch (modifier.type) {
    case "CantBeCountered":
      return t("badges.pendingCantBeCountered");
    case "HasKeyword":
      return t("badges.pendingHasKeyword", { keyword: getKeywordDisplayText(modifier.keyword) });
    case "CastAsThoughFlash":
      return t("badges.pendingFlash");
    case "WithoutPayingManaCost":
      return t("badges.pendingFree");
  }
}

/** A line for each effect that waits for a player's next spell. */
export function pendingSpellLines(
  t: TFunction<"game">, modifiers: readonly PendingNextSpellModifier[], reductions: readonly PendingSpellCostReduction[],
): string[] {
  return [
    ...modifiers.map(({ modifier }) => describeNextSpellModifier(t, modifier)),
    ...reductions.map(({ amount }) => t("badges.pendingCheaper", { amount })),
  ];
}
