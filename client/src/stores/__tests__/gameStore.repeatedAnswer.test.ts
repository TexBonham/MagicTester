/** In a solo game an answer belongs to the question that was open at its click, however long the engine is still at work. */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { GameAction, WaitingFor } from "../../adapter/types";
import { abandonPendingDispatches, dispatchAction, dispatchActionWithOutcome, isDispatchIdle } from "../../game/dispatch";
import { waitingForFactory } from "../../test/factories/gameStateFactory";
import { BEARS, goldfishBoard, goldfishEngine, HUMAN, OPPONENT } from "../../test/helpers/goldfishEngine";
import { useGameStore } from "../gameStore";

vi.mock("../../services/gamePersistence", async (importOriginal) => ({
  ...await importOriginal<typeof import("../../services/gamePersistence")>(),
  loadCheckpoints: vi.fn().mockResolvedValue([]),
  saveOwnedLocalGame: vi.fn().mockResolvedValue(true),
}));
vi.mock("../../game/debugLog", () => ({ debugLog: vi.fn() }));

const choose = (target: number): GameAction => ({ type: "ChooseTarget", data: { target: { Object: target } } });
let engine: ReturnType<typeof goldfishEngine>;
const dispatch = (action: GameAction) => dispatchAction(action);
const sent = () => engine.mutateLocal.mock.calls.flatMap(([{ command }]) => (command.kind === "action" ? [command.action] : []));

const TARGET = { type: "TriggerTargetSelection", data: { player: HUMAN, target_slots: [], selection: { current_slot: 0 } } } as unknown as WaitingFor;
/** Every answer leads to a question that looks the same, as when two triggers of one permanent ask for a target. */
async function start({ solo = true, question = TARGET }: { solo?: boolean; question?: WaitingFor } = {}): Promise<void> {
  engine = goldfishEngine({ ...goldfishBoard(), waiting_for: question });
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

  it("doesn't let another answer through to the next question", async () => {
    await start();
    const answer = engine.keepBusy();
    const clicks = [dispatchActionWithOutcome(choose(7)), dispatchActionWithOutcome(choose(8))];
    answer();
    await expect(Promise.all(clicks)).resolves.toEqual([{ status: "applied" }, { status: "superseded", cause: "queue-dropped" }]);
    expect(sent()).toEqual([choose(7)]);

    await dispatch(choose(8));
    expect(sent()).toEqual([choose(7), choose(8)]);
  });

  it("holds for a card clicked on the board, too", async () => {
    await start();
    engine.offer(choose(7), choose(8));
    await dispatch(choose(6));
    const answer = engine.keepBusy();
    const clicks = [dispatchActionWithOutcome(choose(7)), dispatchActionWithOutcome(choose(8))];
    answer();
    await expect(Promise.all(clicks)).resolves.toEqual([{ status: "applied" }, { status: "superseded", cause: "queue-dropped" }]);
  });

  it("doesn't end a search whose library has just been opened", async () => {
    const search = (data: object) => ({ type: "SearchChoice", data: { player: HUMAN, cards: [], count: 0, other_zones: ["Graveyard"], ...data } }) as WaitingFor;
    await start({ question: {
      type: "ChooseOneOfBranch",
      data: { player: HUMAN, controller: HUMAN, source_id: 1, branches: [{}, {}], branch_descriptions: ["Search library and graveyard", "Search graveyard"] },
    } });
    const open: GameAction = { type: "ChooseBranch", data: { index: 0 } };
    const nothing: GameAction = { type: "SelectCards", data: { cards: [] } };
    const answer = engine.keepBusy();
    engine.scriptNext((state) => ({ state: { ...state, waiting_for: search({ library_owner: HUMAN }) } }));
    const clicks = [dispatch(open), dispatch(open), dispatch(nothing)];
    answer();
    await Promise.all(clicks);

    expect(sent()).toEqual([open]);
  });

  it("lets the player concede while an answer is on its way: conceding answers no question", async () => {
    await start();
    const concede: GameAction = { type: "Concede", data: { player_id: HUMAN } };
    const answer = engine.keepBusy();
    const clicks = [dispatch(choose(7)), dispatch(concede)];
    answer();
    await Promise.all(clicks);

    expect(sent()).toEqual([choose(7), concede]);
  });

  it("lets an answer through that was given right after a setting: a setting answers no question", async () => {
    await start();
    const key: GameAction = { type: "SetLoopRecordingKey", data: { key: "Released" } };
    const answer = engine.keepBusy();
    const clicks = [dispatchActionWithOutcome(key), dispatchActionWithOutcome(choose(7))];
    answer();

    await expect(Promise.all(clicks)).resolves.toEqual([{ status: "applied" }, { status: "applied" }]);
  });

  it("lets a spell through that is cast again right after Cancel: it is no answer", async () => {
    await start();
    const cast: GameAction = { type: "CastSpell", data: { object_id: BEARS, card_id: BEARS, targets: [] } };
    engine.offer(cast);
    const answer = engine.keepBusy();
    engine.scriptNext((state) => ({ state: { ...state, waiting_for: waitingForFactory.priority(HUMAN).build(), priority_player: HUMAN } }));
    const clicks = [dispatchActionWithOutcome({ type: "CancelCast" }), dispatchActionWithOutcome(cast)];
    answer();
    await expect(Promise.all(clicks)).resolves.toEqual([{ status: "applied" }, { status: "applied" }]);
  });

  it("counts when an opponent has answered the same question meanwhile, as with the opening hands", async () => {
    await start({ question: { type: "MulliganDecision", data: { pending: [{ player: HUMAN }, { player: OPPONENT }] } } as unknown as WaitingFor });
    const keep: GameAction = { type: "MulliganDecision", data: { choice: { type: "Keep" } } };
    engine.offer(keep);
    const answer = engine.keepBusy();
    void dispatchAction(keep, OPPONENT);
    const kept = dispatchActionWithOutcome(keep);
    answer();
    await expect(kept).resolves.toEqual({ status: "applied" });
  });

  it("lets both cards clicked on the board through in every other game", async () => {
    await start({ solo: false });
    engine.offer(choose(7), choose(8));
    await dispatch(choose(6));
    const answer = engine.keepBusy();
    const clicks = [dispatchActionWithOutcome(choose(7)), dispatchActionWithOutcome(choose(8))];
    answer();
    await expect(Promise.all(clicks)).resolves.toEqual([{ status: "applied" }, { status: "applied" }]);
  });

  it("lets another answer through when the engine has refused the first", async () => {
    await start();
    const answer = engine.keepBusy();
    engine.scriptNext(() => { throw new Error("not that one"); });
    const first = dispatch(choose(7));
    const second = dispatch(choose(8));
    answer();
    await expect(first).rejects.toThrow("not that one");
    await second;

    expect(sent()).toEqual([choose(7), choose(8)]);
  });

  it("carries out an answer that the app gives by itself as soon as it shows the board", async () => {
    await start();
    const stop = useGameStore.subscribe(({ gameState }, before) => {
      if (gameState === before.gameState) return;
      stop();
      void dispatch(choose(9));
    });
    await dispatchActionWithOutcome({ type: "SetPhaseStops", data: { stops: [] } });

    await vi.waitFor(() => expect(sent()).toContainEqual(choose(9)));
    await vi.waitFor(() => expect(isDispatchIdle()).toBe(true));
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
    // As at every change of the game (`clearPromptOverlayState`).
    abandonPendingDispatches();
    useGameStore.getState().reset();
    await start();
    await dispatch(choose(7));

    expect(sent()).toEqual([choose(7)]);
  });

  it("holds back nothing but the same answer again in every other game", async () => {
    await start({ solo: false });
    engine.offer(choose(7), choose(8));
    await dispatch(choose(6));
    const answer = engine.keepBusy();
    const clicks = [dispatch(choose(7)), dispatch(choose(7)), dispatch(choose(8))];
    answer();
    await Promise.all(clicks);

    expect(sent()).toEqual([choose(6), choose(7), choose(8)]);
  });
});
