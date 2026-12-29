import type { TFunction } from "i18next";

import { isKnownRule, type PlanRule, type Wanted } from "../../services/gamePlan";

/** The kinds of rules in the order in which they are offered. */
export const RULE_KINDS = ["FindFirst", "UseEveryTurn", "PlayEarly", "SaveUntil", "SpareMana", "StopAtLife"] as const satisfies readonly PlanRule["type"][];

/** "Krenko, Mob Boss", or "a Goblin you don't have yet". */
export function wantedText(t: TFunction<"game">, wanted: Wanted): string {
  if (wanted.type === "Card") return wanted.name;
  // English needs another word before a vowel. The other languages say the same twice.
  return t("bots.plan.words.newOfType", { type: wanted.subtype, context: /^[AEIO]/.test(wanted.subtype) ? "an" : undefined });
}

export function kindText(t: TFunction<"game">, rule: PlanRule): string {
  return t(`bots.plan.kinds.${isKnownRule(rule) ? rule.type : "unknown"}`);
}

/** What the rule says beside its kind: "Trumpet Blast, until it wins the game". */
export function ruleWords(t: TFunction<"game">, rule: PlanRule): string {
  if (!isKnownRule(rule)) return t("bots.plan.words.unknown");
  switch (rule.type) {
    case "FindFirst":
      return rule.wanted.map((wanted) => wantedText(t, wanted))
        .reduce((first, next) => t("bots.plan.words.then", { first, next }));
    case "PlayEarly":
    case "UseEveryTurn":
    case "SpareMana":
      return rule.card;
    case "SaveUntil":
      switch (rule.until.type) {
        case "ItWins": return t("bots.plan.words.until.ItWins", { card: rule.card });
        case "XIsAtLeast": return t("bots.plan.words.until.XIsAtLeast", { card: rule.card, x: rule.until.x });
        case "Creatures": return t("bots.plan.words.until.Creatures", { card: rule.card, count: rule.until.count });
        case "Turn": return t("bots.plan.words.until.Turn", { card: rule.card, turn: rule.until.turn });
      }
      break;
    case "StopAtLife":
      return t("bots.plan.words.atLife", { card: rule.card, life: rule.life });
  }
}

/** The whole rule in one line, to name its buttons and to say what became of it. */
export function ruleText(t: TFunction<"game">, rule: PlanRule): string {
  if (!isKnownRule(rule)) return kindText(t, rule);
  return t("bots.plan.words.withKind", { kind: kindText(t, rule), words: ruleWords(t, rule) });
}

/** The cards and the subtypes that the rule names. */
export function namesIn(rule: PlanRule): { cards: string[]; subtypes: string[] } {
  if (!isKnownRule(rule)) return { cards: [], subtypes: [] };
  if (rule.type !== "FindFirst") return { cards: [rule.card], subtypes: [] };
  return {
    cards: rule.wanted.flatMap((wanted) => (wanted.type === "Card" ? [wanted.name] : [])),
    subtypes: rule.wanted.flatMap((wanted) => (wanted.type === "NewOfType" ? [wanted.subtype] : [])),
  };
}
