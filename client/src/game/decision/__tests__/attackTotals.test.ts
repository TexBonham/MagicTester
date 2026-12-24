import { describe, expect, it } from "vitest";

import type { AttackTarget, ObjectId, UnblockedAttackPreview } from "../../../adapter/types.ts";
import { attackTargetKey } from "../../../utils/combat.ts";
import { attackTotals } from "../attackTotals.ts";

const BOB: AttackTarget = { type: "Player", data: 1 };
const CLEO: AttackTarget = { type: "Player", data: 2 };
const SIEGE: AttackTarget = { type: "Battle", data: 1 };

function aimed(...pairs: [ObjectId, AttackTarget | null][]): Map<ObjectId, AttackTarget | null> {
  return new Map(pairs);
}

const PREVIEWS: Record<string, UnblockedAttackPreview> = {
  "10": { damage: 12, life_loss_by_target: { "Player-1": 12, "Player-2": 0 } },
  "11": { damage: 4, life_loss_by_target: { "Player-1": 4, "Player-2": 8 } },
  "12": { damage: 1, life_loss_by_target: { "Player-1": 1 } },
};

describe("attackTotals", () => {
  it("sums the engine's previews for each target apart", () => {
    const totals = attackTotals([10, 11, 12], aimed([10, BOB], [11, CLEO], [12, BOB]), PREVIEWS);

    expect(totals.get(attackTargetKey(BOB))).toEqual({ attackers: 2, damage: 13, lifeLoss: 13 });
    // The engine says what this player loses, which need not be the damage.
    expect(totals.get(attackTargetKey(CLEO))).toEqual({ attackers: 1, damage: 4, lifeLoss: 8 });
    expect(totals.size).toBe(2);
  });

  it("keeps a battle apart from the player with the same number", () => {
    const totals = attackTotals([10, 11], aimed([10, SIEGE], [11, BOB]), PREVIEWS);

    expect(totals.get("Battle-1")).toEqual({ attackers: 1, damage: 12, lifeLoss: 0 });
    expect(totals.get("Player-1")).toEqual({ attackers: 1, damage: 4, lifeLoss: 4 });
  });

  it("leaves out attackers without a target and creatures no longer selected", () => {
    const totals = attackTotals([10, 11], aimed([10, BOB], [11, null], [12, BOB]), PREVIEWS);

    expect([...totals]).toEqual([["Player-1", { attackers: 1, damage: 12, lifeLoss: 12 }]]);
  });

  it("counts attackers the engine gives no preview for, and claims no damage for them", () => {
    expect([...attackTotals([10], aimed([10, BOB]), undefined)])
      .toEqual([["Player-1", { attackers: 1, damage: 0, lifeLoss: 0 }]]);
    expect(attackTotals([], aimed([10, BOB]), PREVIEWS).size).toBe(0);
  });
});
