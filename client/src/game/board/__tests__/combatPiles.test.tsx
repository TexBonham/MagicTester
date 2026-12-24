import { act, renderHook } from "@testing-library/react";
import type { ReactNode } from "react";
import { beforeEach, describe, expect, it } from "vitest";

import type { AttackTarget, ObjectId } from "../../../adapter/types.ts";
import {
  BoardInteractionContext,
  type BoardInteractionState,
} from "../../../components/board/BoardInteractionContext.tsx";
import { useGameStore } from "../../../stores/gameStore.ts";
import { useUiStore } from "../../../stores/uiStore.ts";
import { gameObjectFactory } from "../../../test/factories/gameObjectFactory.ts";
import { buildGameState } from "../../../test/factories/gameStateFactory.ts";
import { groupByName } from "../../../viewmodel/battlefieldProps.ts";
import { splitCombatPiles, useAttackAssignments } from "../combatPiles.ts";

const one: AttackTarget = { type: "Player", data: 1 };
const two: AttackTarget = { type: "Player", data: 2 };
const walker: AttackTarget = { type: "Planeswalker", data: 1 };

const goblins = (...ids: ObjectId[]) => ids.map((id) =>
  gameObjectFactory.withId(id).named("Goblin").creature(1, 1).onBattlefield().build());
const bears = (...ids: ObjectId[]) => ids.map((id) =>
  gameObjectFactory.withId(id).named("Grizzly Bears").creature(2, 2).onBattlefield().build());

const piles = groupByName([...goblins(1, 2, 3, 4), ...bears(5, 6)], undefined, new Set([1, 2, 3, 4]), undefined, false);

const shape = (groups: ReturnType<typeof splitCombatPiles>) =>
  groups.map(({ name, ids, count, representative }) => ({ name, ids, count, shown: representative.id }));

describe("splitCombatPiles", () => {
  it("leaves the piles as they are while nothing attacks", () => {
    expect(splitCombatPiles(piles, new Map())).toEqual(piles);
  });

  it("splits a pile of which only a part attacks", () => {
    expect(shape(splitCombatPiles(piles, new Map([[2, one], [4, one]])))).toEqual([
      { name: "Goblin", ids: [1, 3], count: 2, shown: 1 },
      { name: "Goblin", ids: [2, 4], count: 2, shown: 2 },
      { name: "Grizzly Bears", ids: [5, 6], count: 2, shown: 5 },
    ]);
  });

  it("splits attackers by what they attack, also when the numbers are the same", () => {
    const attack = new Map<ObjectId, AttackTarget | null>([[1, one], [2, walker], [3, one], [4, two]]);
    expect(splitCombatPiles(piles, attack).map((pile) => pile.ids)).toEqual([[1, 3], [2], [4], [5, 6]]);
  });

  it("tells an attacker without a target yet from one that has it and from one that stays", () => {
    const attack = new Map<ObjectId, AttackTarget | null>([[1, null], [2, null], [3, one]]);
    expect(splitCombatPiles(piles, attack).map((pile) => pile.ids)).toEqual([[1, 2], [3], [4], [5, 6]]);
  });

  it("keeps a pile together that attacks one target as a whole", () => {
    const attack = new Map([1, 2, 3, 4].map((id) => [id, one] as const));
    expect(splitCombatPiles(piles, attack)).toEqual(piles);
  });

  it("keeps the endless mark on the parts of an endless pile", () => {
    expect(splitCombatPiles(piles, new Map([[2, one]])).map((pile) => pile.isUnboundedPile)).toEqual([true, true, false]);
  });
});

describe("useAttackAssignments", () => {
  function assignments(committedAttackerIds: number[]) {
    const wrapper = ({ children }: { children: ReactNode }) => (
      <BoardInteractionContext.Provider value={{ committedAttackerIds: new Set(committedAttackerIds) } as BoardInteractionState}>
        {children}
      </BoardInteractionContext.Provider>
    );
    return renderHook(() => useAttackAssignments(), { wrapper }).result;
  }

  beforeEach(() => {
    useUiStore.setState(useUiStore.getInitialState());
    useGameStore.setState({ gameState: buildGameState({ derived: { attack_targets: { 1: one, 3: two } } }) });
  });

  it("takes the declared attack from the engine, and leaves open what it no longer names", () => {
    expect([...assignments([1, 2]).current]).toEqual([[1, one], [2, null]]);
  });

  it("adds the creatures picked so far, with the target chosen for each", () => {
    useUiStore.setState({
      combatMode: "attackers",
      selectedAttackers: [4, 5],
      attackTargetAssignments: new Map([[5, walker]]),
    });
    const result = assignments([]);
    expect([...result.current]).toEqual([[4, null], [5, walker]]);

    act(() => useUiStore.setState({ combatMode: null }));
    expect([...result.current]).toEqual([]);
  });
});
