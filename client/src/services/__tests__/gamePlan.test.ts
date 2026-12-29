import { describe, expect, it } from "vitest";

import { isKnownRule, readGamePlan, type PlanRule } from "../gamePlan";

const KNOWN: PlanRule[] = [
  { type: "FindFirst", wanted: [{ type: "Card", name: "Krenko, Mob Boss" }, { type: "NewOfType", subtype: "Goblin" }] },
  { type: "PlayEarly", card: "Goblin Guide" },
  { type: "SaveUntil", card: "Trumpet Blast", until: { type: "ItWins" } },
  { type: "SaveUntil", card: "Fireball", until: { type: "XIsAtLeast", x: 10 } },
  { type: "SaveUntil", card: "Trumpet Blast", until: { type: "Creatures", count: 5 } },
  { type: "SaveUntil", card: "Siege-Gang Commander", until: { type: "Turn", turn: 8 } },
  { type: "UseEveryTurn", card: "Krenko, Mob Boss" },
  { type: "SpareMana", card: "Krenko, Mob Boss" },
  { type: "StopAtLife", card: "Greed", life: 10 },
];

describe("isKnownRule", () => {
  it.each(KNOWN.map((rule) => [rule.type, rule] as const))("knows %s", (_, rule) => {
    expect(isKnownRule(rule)).toBe(true);
  });

  // As a newer version may write them, or somebody who edits a backup.
  it.each([
    { type: "PlayLate", card: "Forest" },
    { type: "PlayEarly" },
    { type: "FindFirst", wanted: "Forest" },
    { type: "FindFirst", wanted: [] },
    { type: "FindFirst", wanted: [{ type: "Cheapest" }] },
    { type: "SaveUntil", card: "Forest" },
    { type: "SaveUntil", card: "Forest", until: { type: "Never" } },
    { type: "SaveUntil", card: "Forest", until: { type: "Turn", turn: "8" } },
    { type: "StopAtLife", card: "Forest", life: -1 },
    { type: "StopAtLife", card: "Forest", life: 1.5 },
  ])("doesn't claim to know %j", (rule) => {
    expect(isKnownRule(rule as unknown as PlanRule)).toBe(false);
  });
});

describe("readGamePlan", () => {
  it("takes a plan as it is, also with a rule that it doesn't know", () => {
    const plan = { rules: [...KNOWN, { type: "PlayLate", card: "Forest" }] };
    expect(readGamePlan(plan)).toEqual(plan);
  });

  it.each([undefined, null, 5, "rules", [], {}, { rules: null }, { rules: [5] }, { rules: [{ card: "Forest" }] }, { rules: [] }])(
    "sees no plan in %j", (value) => {
      expect(readGamePlan(value)).toBeNull();
    },
  );
});
