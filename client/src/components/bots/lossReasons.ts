import type { ParseKeys } from "i18next";

import type { LossReason } from "../../adapter/types";

/** What beat the player who lost, at the beginning of a line. */
export const WAY_LABELS = {
  LifeTotal: "bots.ways.damage",
  Poison: "bots.ways.poison",
  CommanderDamage: "bots.ways.commanderDamage",
  DrewFromEmptyLibrary: "bots.ways.emptyLibrary",
  Conceded: "bots.ways.conceded",
  EffectStatedLoss: "bots.ways.effect",
  OpponentWon: "bots.ways.effect",
} as const satisfies Record<LossReason, ParseKeys<"game">>;

/** The same within a line. */
export const WAYS_IN_LINE = {
  LifeTotal: "bots.how.damage",
  Poison: "bots.how.poison",
  CommanderDamage: "bots.how.commanderDamage",
  DrewFromEmptyLibrary: "bots.how.emptyLibrary",
  Conceded: "bots.how.conceded",
  EffectStatedLoss: "bots.how.effect",
  OpponentWon: "bots.how.effect",
} as const satisfies Record<LossReason, ParseKeys<"game">>;

/** Whether the card alone says how the game was won: its own text ends the game. */
export function endsGameItself(reason: LossReason): boolean {
  return reason === "EffectStatedLoss" || reason === "OpponentWon";
}
