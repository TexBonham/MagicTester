import { describe, expect, it } from "vitest";

import type { GameObject } from "../../../adapter/types";
import { gameObjectFactory } from "../../../test/factories/gameObjectFactory";
import { tileStates, type CombatStanding, type TileFacts } from "../tileState";

const READY: CombatStanding = { type: "own", role: "Attack", ready: true };
const HELD: CombatStanding = { type: "own", role: "Attack", ready: false };
const OUT = { phase_status: { status: "PhasedOut", cause: "Directly" } } as const;

const states = (card: GameObject, facts: Partial<TileFacts> = {}) =>
  tileStates(card, { standing: READY, counters: {}, fighting: false, ...facts }).map(({ type }) => type);
const creature = (extra: Partial<GameObject> = {}) => gameObjectFactory.creature(2, 2).build(extra);

describe("what a card says about its state", () => {
  it("says everything that applies, in the order that the player reads it", () => {
    const everything = creature({
      tapped: true, has_summoning_sickness: true, ...OUT, attached_to: { type: "Object", data: 9 }, damage_marked: 1,
      attachments: [7], loyalty: 3, is_commander: true,
    });

    expect(states(everything, { standing: HELD, counters: { pills: [{ counter: "P1P1", count: 2 }] } })).toEqual([
      "tapped", "justArrived", "phasedOut", "on", "damage", "counters", "attached", "loyalty", "commander",
    ]);
  });

  it("says why a creature can't attack only where nothing else says it", () => {
    expect(states(creature(), { standing: HELD })).toEqual(["cant"]);
    expect(states(creature({ tapped: true }), { standing: HELD })).toEqual(["tapped"]);
    expect(states(creature({ has_summoning_sickness: true }), { standing: HELD })).toEqual(["justArrived"]);
    expect(states(creature(OUT), { standing: HELD })).toEqual(["phasedOut"]);
    expect(states(creature(), { standing: HELD, fighting: true })).toEqual([]);
    expect(states(creature(), { standing: READY })).toEqual([]);
  });

  it("puts \"Can't attack\" before what the card carries", () => {
    expect(states(creature({ damage_marked: 1, attachments: [7] }), { standing: HELD })).toEqual(["cant", "damage", "attached"]);
  });

  it("says who can't block outside the player's attack, and no longer who is new", () => {
    const held: CombatStanding = { type: "own", role: "Block", ready: false };

    expect(tileStates(creature(), { standing: held, counters: {}, fighting: false })).toEqual([{ type: "cant", role: "Block" }]);
    expect(states(creature({ has_summoning_sickness: true }), { standing: { ...held, ready: true } })).toEqual([]);
  });

  it("claims nothing about fighting while the engine says nothing, nor about an opponent's creature", () => {
    expect(states(creature({ has_summoning_sickness: true }), { standing: { type: "unknown" } })).toEqual(["justArrived"]);
    expect(states(creature(), { standing: { type: "unknown" } })).toEqual([]);
    expect(states(creature({ has_summoning_sickness: true }), { standing: { type: "opponent" } })).toEqual([]);
  });

  it("calls lands and artifacts ready, but never a creature, nor a card that isn't tapped for anything", () => {
    expect(states(gameObjectFactory.land().build())).toEqual(["ready"]);
    expect(states(gameObjectFactory.artifact().build())).toEqual(["ready"]);
    expect(states(gameObjectFactory.artifact().tapped().build())).toEqual(["tapped"]);
    expect(states(gameObjectFactory.land().build(OUT))).toEqual(["phasedOut"]);
    expect(states(gameObjectFactory.enchantment().build())).toEqual([]);
    expect(states(creature({ card_types: { supertypes: [], core_types: ["Artifact", "Creature"], subtypes: [] } }))).toEqual([]);
  });

  it("counts every counter that the engine shows, and says when they have no end", () => {
    const count = (magnitude?: "Unbounded") => tileStates(creature(), {
      standing: READY, fighting: false, counters: { pills: [{ counter: "P1P1", count: 2 }, { counter: "stun", count: 1, magnitude }] },
    });

    expect(count()).toEqual([{ type: "counters", count: 3 }]);
    expect(count("Unbounded")).toEqual([{ type: "counters", count: "∞" }]);
  });
});
