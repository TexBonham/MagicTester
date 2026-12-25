/** A second click on an answer, while the engine is still at work on the first, answers nothing else in a solo game. */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { GameAction } from "../../adapter/types";
import { abandonPendingDispatches } from "../../game/dispatch";
import { goldfishEngine } from "../../test/helpers/goldfishEngine";
import { useGameStore } from "../gameStore";

vi.mock("../../services/gamePersistence", async (importOriginal) => ({
  ...await importOriginal<typeof import("../../services/gamePersistence")>(),
  loadCheckpoints: vi.fn().mockResolvedValue([]),
  saveOwnedLocalGame: vi.fn().mockResolvedValue(true),
}));
vi.mock("../../game/debugLog", () => ({ debugLog: vi.fn() }));

const choose = (target: number): GameAction => ({ type: "ChooseTarget", data: { target: { Object: target } } });
let engine: ReturnType<typeof goldfishEngine>;
const dispatch = (action: GameAction) => useGameStore.getState().dispatch(action);
const sent = () => engine.mutateLocal.mock.calls.flatMap(([{ command }]) => (command.kind === "action" ? [command.action] : []));

async function start({ solo = true } = {}): Promise<void> {
  engine = goldfishEngine();
  useGameStore.getState().setGameMode("ai");
  useGameStore.setState({ soloPractice: solo });
  await expect(useGameStore.getState().initGame("repeats", engine.adapter)).resolves.toBe("installed");
}
beforeEach(() => {
  localStorage.clear();
  abandonPendingDispatches();
  useGameStore.getState().reset();
});
afterEach(() => useGameStore.getState().reset());

describe("an answer that is given again before the engine has taken it", () => {
  it("counts once, so that the next question doesn't get it", async () => {
    await start();
    const answer = engine.keepBusy();
    const clicks = [dispatch(choose(7)), dispatch(choose(7)), dispatch(choose(7))];
    answer();
    await Promise.all(clicks);

    expect(sent()).toEqual([choose(7)]);
  });

  it("doesn't take another answer with it", async () => {
    await start();
    const answer = engine.keepBusy();
    const clicks = [dispatch(choose(7)), dispatch(choose(8))];
    answer();
    await Promise.all(clicks);

    expect(sent()).toEqual([choose(7), choose(8)]);
  });

  it("counts again once the first has been taken, or has failed", async () => {
    await start();
    await dispatch(choose(7));
    await dispatch(choose(7));
    expect(sent()).toHaveLength(2);

    engine.scriptNext(() => { throw new Error("no answer"); });
    await expect(dispatch(choose(7))).rejects.toThrow("no answer");
    await dispatch(choose(7));
    expect(sent()).toHaveLength(4);
  });

  it("counts in a new game, whatever the one before is still at work on", async () => {
    await start();
    engine.keepBusy();
    void dispatch(choose(7));
    useGameStore.getState().reset();
    await start();
    await dispatch(choose(7));

    expect(sent()).toEqual([choose(7)]);
  });

  it("is sent as before in every other game", async () => {
    await start({ solo: false });
    const answer = engine.keepBusy();
    const clicks = [dispatch(choose(7)), dispatch(choose(7))];
    answer();
    await Promise.all(clicks);

    expect(sent()).toEqual([choose(7), choose(7)]);
  });
});
