import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { GameLogEntry } from "../../adapter/types";
import { useGameStore } from "../gameStore";
import { useReplayStore } from "../replayStore";

vi.mock("../../adapter/replay-adapter", () => ({
  ReplayAdapter: vi.fn().mockImplementation(function () {
    return {
      initialize: async () => {},
      loadReplay: async () => 6,
      header: async () => ({}),
      seek: async (index: number) => ({ players: [], turn_number: index }),
      dispose: () => {},
    };
  }),
}));

/** An entry as the program sends it: each action counts its own entries from 0. */
const entry = (turn: number, text: string, seq = 0): GameLogEntry =>
  ({ seq, turn, phase: "PreCombatMain", category: "Turn", segments: [{ type: "Text", value: text }] });
/** Six actions; turn 1 begins with the second, turn 2 with the fourth, turn 3 with the last. */
const LOG = [
  [entry(0, "keeps")],
  [entry(1, "turn 1"), entry(1, "draws", 1)],
  [],
  [entry(1, "ends"), entry(2, "turn 2", 1)],
  [entry(2, "attacks")],
  [entry(3, "turn 3")],
];

const store = useReplayStore.getState;
const shown = () => useGameStore.getState().logHistory.map(({ segments }) => segments[0].type === "Text" && segments[0].value);

afterEach(() => store().unload());

describe("a replay with a log", () => {
  beforeEach(() => store().loadReplay("{}", LOG));

  it("shows at each step what was written until then", async () => {
    expect(shown()).toEqual([]);
    await store().seek(1);
    expect(shown()).toEqual(["keeps"]);
    await store().seek(4);
    expect(shown()).toEqual(["keeps", "turn 1", "draws", "ends", "turn 2"]);
    await store().seek(6);
    expect(shown()).toHaveLength(7);
    await store().seek(2);
    expect(shown()).toEqual(["keeps", "turn 1", "draws"]);
  });

  it("numbers the entries through, and keeps them the same from step to step", async () => {
    await store().seek(6);
    const all = useGameStore.getState().logHistory;
    expect(all.map(({ seq }) => seq)).toEqual([0, 1, 2, 3, 4, 5, 6]);

    await store().seek(4);
    expect(useGameStore.getState().logHistory[3]).toBe(all[3]);
  });

  it("goes from turn to turn", async () => {
    const at = async (step: () => Promise<void>) => {
      await step();
      return store().currentIndex;
    };
    expect(store().turnSteps).toEqual([2, 4, 6]);
    expect(await at(store().nextTurn)).toBe(2);
    expect(await at(store().nextTurn)).toBe(4);
    await store().seek(5);
    // First back to the beginning of the turn it is in.
    expect(await at(store().previousTurn)).toBe(4);
    expect(await at(store().previousTurn)).toBe(2);
    expect(await at(store().previousTurn)).toBe(0);
    expect(await at(store().previousTurn)).toBe(0);

    await store().seek(6);
    expect(await at(store().nextTurn)).toBe(6);
  });

  it("leaves no log behind", async () => {
    await store().seek(6);
    store().unload();

    expect(shown()).toEqual([]);
    expect(store().turnSteps).toEqual([]);
  });
});

it("knows no log and no turns of a replay without them", async () => {
  await store().loadReplay("{}");
  await store().seek(5);

  expect(shown()).toEqual([]);
  expect(store()).toMatchObject({ hasLog: false, turnSteps: [] });
});
