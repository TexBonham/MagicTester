import { describe, expect, it } from "vitest";

import type { CombatReadyView, GameObject, GameState } from "../../../adapter/types";
import type { GroupedPermanent } from "../../../viewmodel/battlefieldProps";
import { gameObjectFactory } from "../../../test/factories/gameObjectFactory";
import { gameStateFactory } from "../../../test/factories/gameStateFactory";
import { boardView, tableRows } from "../tableRows";

let next = 1;
const creature = (name: string, extra: Partial<GameObject> = {}) =>
  gameObjectFactory.creature(1, 1).named(name).withId(next++).build(extra);
const of = (kind: "land" | "artifact" | "enchantment" | "planeswalker", name: string, extra: Partial<GameObject> = {}) =>
  gameObjectFactory[kind]().named(name).withId(next++).build(extra);
const types = (core_types: string[], subtypes: string[] = []) => ({ card_types: { supertypes: [], core_types, subtypes } });
const table = (...objects: GameObject[]): GameState => gameStateFactory.withPlayers(0, 1).withObjects(...objects).build();
const readyTo = (role: CombatReadyView["role"], ...creatures: GameObject[]): CombatReadyView =>
  ({ role, creatures: creatures.map(({ id }) => id) });

const rowsOf = (state: GameState, ready: CombatReadyView | undefined) => tableRows(boardView(state, 0), ready);
const names = (piles: readonly GroupedPermanent[]) => piles.map(({ name, count }) => (count === 1 ? name : `${name} ×${count}`));
function shown(state: GameState, ready: CombatReadyView | undefined) {
  const rows = rowsOf(state, ready);
  return { ready: names(rows.ready), waiting: names(rows.waiting), others: names(rows.others), lands: names(rows.lands) };
}

describe("which row a card stands in", () => {
  it("puts the creatures that the engine calls ready in the first row, and the others in the second", () => {
    const baloth = creature("Baloth"), wall = creature("Wall"), elf = creature("Elf", { tapped: true });

    expect(shown(table(baloth, wall, elf), readyTo("Attack", baloth)))
      .toEqual({ ready: ["Baloth"], waiting: ["Wall", "Elf"], others: [], lands: [] });
  });

  it("claims nothing while the engine does not say who is ready", () => {
    expect(shown(table(creature("Baloth"), creature("Elf", { tapped: true })), undefined))
      .toEqual({ ready: [], waiting: ["Baloth", "Elf"], others: [], lands: [] });
  });

  it("counts a creature land and an animated artifact among the creatures", () => {
    const arbor = of("land", "Dryad Arbor", types(["Land", "Creature"]));
    const golem = of("artifact", "Animated Rock", types(["Artifact", "Creature"]));

    expect(shown(table(arbor, golem, of("land", "Forest")), readyTo("Attack", arbor)))
      .toEqual({ ready: ["Dryad Arbor"], waiting: ["Animated Rock"], others: [], lands: ["Forest"] });
  });

  it("puts equal attached cards into one pile only where they are on the same card or player", () => {
    const [bear, boar] = [creature("Bear"), creature("Boar")];
    const on = (type: "Object" | "Player", data: number) => ({ attached_to: { type, data } });
    const role = (extra: Partial<GameObject>) => of("enchantment", "Monster Role", { ...types(["Enchantment"], ["Aura", "Role"]), is_token: true, ...extra });
    const boots = (extra: Partial<GameObject> = {}) => of("artifact", "Boots", { ...types(["Artifact"], ["Equipment"]), ...extra });
    const cards = [
      boots(on("Object", bear.id)), role(on("Object", bear.id)), boots(), role(on("Object", boar.id)), role(on("Object", bear.id)),
      boots(), role(on("Player", bear.id)),
    ];

    const { others } = rowsOf(table(bear, boar, ...cards), undefined);

    expect(others.map(({ ids }) => ids)).toEqual([[0], [2, 5], [1, 4], [3], [6]].map((pile) => pile.map((at) => cards[at].id)));
  });

  it("gives every other permanent a place of its own, also attached cards", () => {
    const bear = creature("Bear");
    const sword = of("artifact", "Sword", { ...types(["Artifact"], ["Equipment"]), attached_to: { type: "Object", data: bear.id } });
    const theirs = creature("Their Bear", { owner: 1, controller: 1 });
    const pacifism = of("enchantment", "Pacifism", { ...types(["Enchantment"], ["Aura"]), attached_to: { type: "Object", data: theirs.id } });
    const carrier = { ...bear, attachments: [sword.id] };

    expect(shown(table(carrier, sword, pacifism, theirs, of("planeswalker", "Freyalise")), readyTo("Attack", carrier)))
      .toEqual({ ready: ["Bear"], waiting: [], others: ["Freyalise", "Sword", "Pacifism"], lands: [] });
  });

  it("leaves out what an opponent controls, and keeps what the player took from one", () => {
    const stolen = creature("Stolen Bear", { owner: 1, controller: 0 });

    expect(shown(table(stolen, creature("Lost Bear", { controller: 1 })), undefined).waiting).toEqual(["Stolen Bear"]);
  });

  it("has nothing to show without a game", () => {
    expect(tableRows(boardView(null, 0), undefined)).toEqual({ ready: [], waiting: [], others: [], lands: [], readyLands: 0 });
  });
});

describe("the order in a row", () => {
  it("starts with the commander, and with what is not tapped", () => {
    const elf = creature("Elf"), omnath = creature("Omnath", { is_commander: true });
    const tapped = creature("Tapped Elf", { tapped: true }), fresh = creature("Fresh Elf", { has_summoning_sickness: true });

    expect(shown(table(elf, omnath, tapped, fresh), readyTo("Attack", elf, omnath)))
      .toMatchObject({ ready: ["Omnath", "Elf"], waiting: ["Fresh Elf", "Tapped Elf"] });
  });

  it("puts the lands that are ready first, and says how many they are", () => {
    const state = table(
      of("land", "Forest", { tapped: true }), of("land", "Forest"), of("land", "Nykthos"), of("land", "Forest"),
      of("land", "Castle", { phase_status: { status: "PhasedOut", cause: "Directly" } }),
    );
    const { lands, readyLands } = rowsOf(state, undefined);

    expect(names(lands)).toEqual(["Forest ×2", "Nykthos", "Forest", "Castle"]);
    expect(readyLands).toBe(3);
  });
});

describe("piles", () => {
  it("makes one pile of equal cards, but never across rows", () => {
    const swarm = Array.from({ length: 5 }, () => creature("Scute Swarm"));

    expect(shown(table(...swarm), readyTo("Attack", swarm[1], swarm[3])))
      .toMatchObject({ ready: ["Scute Swarm ×2"], waiting: ["Scute Swarm ×3"] });
  });

  it("never mixes phased-out cards with others", () => {
    const out = { phase_status: { status: "PhasedOut", cause: "Directly" } } as const;

    expect(shown(table(creature("Elf"), creature("Elf", out), creature("Elf"), of("artifact", "Clue"), of("artifact", "Clue", out)), undefined))
      .toMatchObject({ waiting: ["Elf ×2", "Elf"], others: ["Clue", "Clue"] });
  });

  it("puts a land or an artifact that came this turn into the pile of its equals", () => {
    const [forest, clue] = [() => of("land", "Forest"), () => of("artifact", "Clue")];
    const fresh = { has_summoning_sickness: true };
    const state = table(forest(), forest(), of("land", "Forest", fresh), clue(), of("artifact", "Clue", fresh));

    for (const ready of [readyTo("Attack"), readyTo("Block"), undefined]) {
      expect(shown(state, ready)).toMatchObject({ others: ["Clue ×2"], lands: ["Forest ×3"] });
    }
  });

  it("tells new creatures from the others only while that decides who can attack", () => {
    const old = creature("Beast"), fresh = creature("Beast", { has_summoning_sickness: true });
    const state = table(old, fresh);

    expect(shown(state, readyTo("Block", old, fresh)).ready).toEqual(["Beast ×2"]);
    expect(shown(state, readyTo("Attack", old))).toMatchObject({ ready: ["Beast"], waiting: ["Beast"] });
    expect(shown(state, undefined).waiting).toEqual(["Beast", "Beast"]);
  });
});
