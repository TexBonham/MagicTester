/** Going through a replay whose steps take their time: the engine plays the game again for a step far away. */
import { afterEach, beforeEach, expect, it, vi } from "vitest";

import { useGameStore } from "../gameStore";
import { useReplayStore } from "../replayStore";

const engine = vi.hoisted(() => ({ asked: [] as number[], answer: (() => {}) as () => void, fail: (() => {}) as () => void }));

vi.mock("../../adapter/replay-adapter", () => ({
  ReplayAdapter: vi.fn().mockImplementation(function () {
    let loaded = false;
    return {
      initialize: async () => {},
      loadReplay: async () => 40,
      header: async () => ({}),
      seek: (index: number) => {
        const state = { players: [], turn_number: index };
        if (!loaded) {
          loaded = true;
          return Promise.resolve(state);
        }
        engine.asked.push(index);
        return new Promise((resolve, reject) => {
          engine.answer = () => resolve(state);
          engine.fail = () => reject(new Error("Worker disposed"));
        });
      },
      dispose: () => {},
    };
  }),
}));

const store = useReplayStore.getState;
const shown = () => useGameStore.getState().gameState?.turn_number;
const settle = async () => {
  for (let i = 0; i < 10; i++) await Promise.resolve();
};
const answer = async () => {
  engine.answer();
  await settle();
};

beforeEach(async () => {
  engine.asked = [];
  await store().loadReplay("{}", { log: [], turnStarts: [5, 20, 30] });
});
afterEach(() => {
  store().unload();
  vi.useRealTimers();
});

it("asks for one step at a time, and next only for the one that was wanted last", async () => {
  void store().seek(10);
  void store().seek(17);
  void store().seek(25);
  expect(engine.asked).toEqual([10]);
  expect(store().goal).toBe(25);

  await answer();
  expect(engine.asked).toEqual([10, 25]);
  await answer();
  expect(shown()).toBe(25);
  expect(store()).toMatchObject({ currentIndex: 25, goal: null });
});

it("counts steps and turns from where it is going to", async () => {
  void store().seek(10);
  void store().stepForward();
  void store().stepForward();
  expect(store().goal).toBe(12);
  void store().nextTurn();
  expect(store().goal).toBe(20);
  void store().nextTurn();
  expect(store().goal).toBe(30);
  void store().previousTurn();
  expect(store().goal).toBe(20);

  await answer();
  await answer();
  expect(engine.asked).toEqual([10, 20]);
});

it("doesn't pile up steps while it plays", async () => {
  vi.useFakeTimers();
  store().play();
  await vi.advanceTimersByTimeAsync(3000);
  expect(engine.asked).toEqual([1]);

  await answer();
  await vi.advanceTimersByTimeAsync(500);
  expect(engine.asked).toEqual([1, 2]);

  // Nor does it take the player back who goes elsewhere meanwhile.
  void store().seek(30);
  await vi.advanceTimersByTimeAsync(3000);
  expect(store().goal).toBe(30);
});

it("leaves nothing behind when the player goes while a step is worked out", async () => {
  void store().seek(10);
  store().unload();
  engine.fail();
  await settle();
  expect(store()).toMatchObject({ error: null, goal: null });

  await store().loadReplay("{}");
  void store().seek(7);
  store().unload();
  await answer();
  expect(useGameStore.getState().gameState).toBeNull();
});

it("says that a step can't be worked out, and stops there", async () => {
  void store().seek(10);
  void store().seek(11);
  engine.fail();
  await settle();

  expect(store()).toMatchObject({ error: "Worker disposed", goal: null, currentIndex: 0 });
  expect(engine.asked).toEqual([10]);
});
