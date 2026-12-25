/** Aiming attackers from the table view: which player is aimed at, and who is sent where. */
import { beforeEach, expect, it } from "vitest";

import type { AttackTarget } from "../../adapter/types";
import { useUiStore } from "../uiStore";

const ANNA: AttackTarget = { type: "Player", data: 1 };
const BEN: AttackTarget = { type: "Player", data: 2 };
const store = useUiStore;
const attack = () => ({
  selected: store.getState().selectedAttackers,
  aims: Object.fromEntries(store.getState().attackTargetAssignments),
});

beforeEach(() => store.setState(store.getInitialState(), true));

it("sends creatures to a target, and one that is already sent changes its target", () => {
  const { aimAttackers } = store.getState();

  aimAttackers([10, 11], ANNA);
  aimAttackers([11, 12], BEN);

  expect(attack()).toEqual({ selected: [10, 11, 12], aims: { 10: ANNA, 11: BEN, 12: BEN } });
});

it("takes creatures out of the attack with no target, and leaves the others alone", () => {
  const { aimAttackers } = store.getState();
  aimAttackers([10, 11, 12], ANNA);

  aimAttackers([10, 12, 99], null);

  expect(attack()).toEqual({ selected: [11], aims: { 11: ANNA } });
});

it("gives the board a new map each time, so that it draws the change", () => {
  const { aimAttackers } = store.getState();
  aimAttackers([10], ANNA);
  const before = store.getState().attackTargetAssignments;

  aimAttackers([10], BEN);

  expect(store.getState().attackTargetAssignments).not.toBe(before);
  expect(before.get(10)).toEqual(ANNA);
});

it("forgets the aim and every target when the attack is over", () => {
  store.getState().setAttackAim(BEN);
  store.getState().aimAttackers([10], BEN);
  expect(store.getState().attackAim).toEqual(BEN);

  store.getState().clearCombatSelection();

  expect(store.getState().attackAim).toBeNull();
  expect(attack()).toEqual({ selected: [], aims: {} });
});
