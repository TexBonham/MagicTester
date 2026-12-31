/**
 * Undo in solo practice: it takes back spells and lands too, up to 20 plays, and marks the game as
 * practice when it goes back past cards the player has seen.
 *
 * The games here run on the path a solo game really takes: an owned local engine whose checkpoints
 * `runLocalMutationInline` makes (`goldfishEngine`), the store, the dispatch pipeline, and, where
 * the test is about them, the automatic passes, the AI seat and the settings sync.
 */
import { cleanup, renderHook } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { GameAction, GameEvent, GameState, InteractionSubmission } from "../../adapter/types";
import { persistedGameStateView } from "../../adapter/types";
import { createGameLoopController, type GameLoopController } from "../../game/controllers/gameLoopController";
import { abandonPendingDispatches, dispatchAction, dispatchInteraction, undoLastAction } from "../../game/dispatch";
import { useGameDispatch } from "../../hooks/useGameDispatch";
import { useGameplayPreferencesSync } from "../../hooks/useGameplayPreferencesSync";
import {
  BEARS,
  CRYSTAL_BALL,
  FOREST_IN_HAND,
  HUMAN,
  LANDS,
  LIBRARY,
  OPPONENT,
  goldfishEngine,
} from "../../test/helpers/goldfishEngine";
import { waitingForFactory } from "../../test/factories/gameStateFactory";
import { effectivePriorityPassingMode, selectPriorityMode } from "../effectivePriorityPassingMode";
import { useGameStore } from "../gameStore";
import { usePreferencesStore } from "../preferencesStore";

vi.mock("../../services/gamePersistence", async (importOriginal) => ({
  ...await importOriginal<typeof import("../../services/gamePersistence")>(),
  loadCheckpoints: vi.fn().mockResolvedValue([]),
  saveOwnedLocalGame: vi.fn().mockResolvedValue(true),
}));
// `debugLog` writes into the game log.
vi.mock("../../game/debugLog", () => ({ debugLog: vi.fn() }));

const GAME = "solo-game";
const CAST_BEARS: GameAction = { type: "CastSpell", data: { object_id: BEARS, card_id: BEARS, targets: [] } };
const PLAY_FOREST: GameAction = { type: "PlayLand", data: { object_id: FOREST_IN_HAND, card_id: FOREST_IN_HAND } };
const PASS: GameAction = { type: "PassPriority" };
const USE_CRYSTAL_BALL: GameAction = { type: "ActivateAbility", data: { source_id: CRYSTAL_BALL, ability_index: 0 } };

let engine: ReturnType<typeof goldfishEngine>;
let loop: GameLoopController | undefined;

async function startGame({ solo = true }: { solo?: boolean } = {}): Promise<void> {
  engine = goldfishEngine();
  const store = useGameStore.getState();
  store.setGameMode("ai");
  useGameStore.setState({ soloPractice: solo, aiSeatIds: [OPPONENT] });
  await expect(store.initGame(GAME, engine.adapter)).resolves.toBe("installed");
}

/** The AI seat and the automatic passes, as `GameProvider` starts them. */
function startLoop(): void {
  loop = createGameLoopController({ mode: "ai", playerCount: 2, aiSeats: [{ playerId: OPPONENT, difficulty: "Passive" }] });
  loop.start();
}

function board(): GameState {
  const { gameState } = useGameStore.getState();
  if (!gameState) throw new Error("No board is shown");
  return gameState;
}

const hand = () => board().players[HUMAN].hand;
const tappedLands = () => LANDS.filter((id) => board().objects[id].tapped);
const steps = () => useGameStore.getState().stateHistory.length;
const marked = () => useGameStore.getState().practiceMarked;

beforeEach(() => {
  vi.useFakeTimers();
  localStorage.clear();
  usePreferencesStore.setState({ animationSpeedMultiplier: 1, priorityPassingMode: "Standard", phaseStops: [] });
  abandonPendingDispatches();
  useGameStore.getState().reset();
});

afterEach(() => {
  cleanup();
  loop?.dispose();
  loop = undefined;
  abandonPendingDispatches();
  useGameStore.getState().reset();
  vi.restoreAllMocks();
  vi.useRealTimers();
});

describe("taking back plays in solo practice", () => {
  it.each([
    ["the board", (action: GameAction) => dispatchAction(action)],
    ["a dialog", (action: GameAction) => renderHook(() => useGameDispatch()).result.current(action)],
  ])("puts a spell cast from %s back in hand and untaps its lands", async (_from, send) => {
    await startGame();
    await send(CAST_BEARS);
    expect(hand()).toEqual([FOREST_IN_HAND]);
    expect(tappedLands()).toEqual([...LANDS]);

    await undoLastAction();

    expect(hand()).toEqual([FOREST_IN_HAND, BEARS]);
    expect(tappedLands()).toEqual([]);
    expect(board().stack).toEqual([]);
    expect(engine.live()).toEqual(board());
  });

  it("puts a land played back in hand", async () => {
    await startGame();
    await dispatchAction(PLAY_FOREST);
    expect(board().battlefield).toContain(FOREST_IN_HAND);

    await undoLastAction();

    expect(hand()).toEqual([FOREST_IN_HAND, BEARS]);
    expect(board().battlefield).not.toContain(FOREST_IN_HAND);
  });

  it("takes back a spell that has resolved in one step, since no step starts with it on the stack", async () => {
    await startGame();
    await dispatchAction(CAST_BEARS);
    await dispatchAction(PASS);
    expect(board().battlefield).toContain(BEARS);
    expect(steps()).toBe(1);

    await undoLastAction();

    expect(hand()).toEqual([FOREST_IN_HAND, BEARS]);
    expect(tappedLands()).toEqual([]);
  });

  it("takes back a choice made while a spell resolves, since the engine takes the spell off the stack first", async () => {
    await startGame();
    await dispatchAction(CAST_BEARS);
    // A tutor: the pass that resolves it asks for a card, and the answer puts one in hand.
    engine.scriptNext((state) => ({
      state: { ...state, stack: [], waiting_for: waitingForFactory.searchChoice({ player: HUMAN, cards: LIBRARY }).build() },
    }));
    await dispatchAction(PASS);
    engine.scriptNext((state) => ({ state: { ...state, turn_number: 9 } }));
    await dispatchAction({ type: "SelectCards", data: { cards: [LIBRARY[0]] } });
    expect(board().turn_number).toBe(9);

    await undoLastAction();
    expect(board()).toMatchObject({ turn_number: 3, waiting_for: { type: "SearchChoice" } });
    await undoLastAction();
    expect(hand()).toEqual([FOREST_IN_HAND, BEARS]);
  });

  /** The engine takes the newest spell off the stack and says so. */
  function cancelCast(): Promise<void> {
    // The card flies back to the hand, which is not what these are about.
    usePreferencesStore.setState({ animationSpeedMultiplier: 0 });
    engine.scriptNext((state) => ({
      state: { ...state, stack: state.stack.slice(0, -1), players: board().players },
      events: [{ type: "SpellCastCancelled", data: { player_id: HUMAN, object_id: BEARS, returned_to: "Hand" } }],
    }));
    return dispatchAction({ type: "CancelCast" });
  }

  it("leaves no step for a cast that was cancelled", async () => {
    await startGame();
    await dispatchAction(PLAY_FOREST);
    await dispatchAction(CAST_BEARS);
    expect(steps()).toBe(2);
    await cancelCast();
    expect(steps()).toBe(1);

    await undoLastAction();
    expect(hand()).toEqual([FOREST_IN_HAND, BEARS]);
  });

  it("keeps the step of the spell below a cancelled one", async () => {
    await startGame();
    await dispatchAction(CAST_BEARS);
    engine.scriptNext((state) => ({ state: { ...state, stack: [...state.stack, ...state.stack] } }));
    await dispatchAction({ type: "CastSpell", data: { object_id: 99, card_id: 99, targets: [] } });
    await cancelCast();

    expect(board().stack).toHaveLength(1);
    expect(steps()).toBe(1);
  });

  it("takes back an answer to an engine-authored prompt", async () => {
    await startGame();
    const answer = { interactionId: "prompt", response: { type: "number", data: { value: 1 } } } as InteractionSubmission;
    engine.scriptNext((state) => ({ state: { ...state, turn_number: 9 } }));
    await expect(dispatchInteraction(answer)).resolves.toEqual({ status: "applied" });
    expect(board().turn_number).toBe(9);

    await undoLastAction();

    expect(board().turn_number).toBe(3);
  });

  it("outside solo practice a spell, a land and an answer leave nothing to take back", async () => {
    await startGame({ solo: false });
    await dispatchAction(PLAY_FOREST);
    await dispatchInteraction({ interactionId: "prompt", response: { type: "number", data: { value: 1 } } } as InteractionSubmission);
    await dispatchAction(CAST_BEARS);

    expect(steps()).toBe(0);
  });

  it.each([[true, 20], [false, 5]])("with solo practice %s keeps the last %i plays and the last 5 turns", async (solo, limit) => {
    await startGame({ solo });
    for (let turn = 1; turn <= 25; turn += 1) {
      engine.scriptNext((state) => ({ state: { ...state, turn_number: turn } }));
      await dispatchAction(USE_CRYSTAL_BALL);
      const snapshot = await engine.adapter.getSnapshot();
      useGameStore.getState().commitEngineSnapshot(snapshot, {
        turnCheckpoint: { kind: "captured", context: snapshot.localPosition!, state: { state: snapshot.state } },
      });
    }

    const { stateHistory, turnCheckpoints } = useGameStore.getState();
    // The newest step is the board before the last play, of turn 24.
    expect(stateHistory.map(({ state }) => persistedGameStateView(state).turn_number))
      .toEqual(Array.from({ length: limit }, (_, index) => 25 - limit + index));
    expect(turnCheckpoints).toHaveLength(5);
  });
});

describe("undo while the game plays on by itself", () => {
  /** Lets the AI seat and the automatic passes run. */
  const wait = (ms: number) => vi.advanceTimersByTimeAsync(ms);

  it.each([
    ["before the opponent acts", 4],
    ["after the opponent's turn", 5],
  ])("returns to the player's last decision %s, and stays there", async (_when, turn) => {
    await startGame();
    startLoop();
    renderHook(() => useGameplayPreferencesSync());
    await wait(0);
    await dispatchAction(PLAY_FOREST);
    await dispatchAction(PASS);
    // A do-nothing opponent acts as soon as it is let, and the player's own windows pass by themselves.
    if (turn === 5) await wait(1_000);
    expect(board().turn_number).toBe(turn);

    await undoLastAction();
    // The app sends its settings again.
    await wait(100);
    const decision = board();
    expect(decision).toMatchObject({ turn_number: 3, active_player: HUMAN, priority_player: HUMAN });
    expect(decision.battlefield).toContain(FOREST_IN_HAND);

    // Long enough for the opponent's turn, had anything passed again.
    await wait(10_000);
    expect(board()).toEqual(decision);
    expect(engine.live()).toEqual(decision);
  });

  it.each(["Standard", "SkipLowUseWindows", "FullControl"] as const)(
    "ends an Auto-pass picked over %s, so the game does not pass the decision again",
    async (saved) => {
      usePreferencesStore.setState({ priorityPassingMode: saved });
      await startGame();
      startLoop();
      renderHook(() => useGameplayPreferencesSync());
      await wait(0);
      await dispatchAction(PLAY_FOREST);
      selectPriorityMode("AutoPass");
      await wait(1_000);
      expect(board().turn_number).toBe(5);

      await undoLastAction();
      await wait(10_000);
      expect(board()).toMatchObject({ turn_number: 3, active_player: HUMAN });
      expect(hand()).toEqual([FOREST_IN_HAND, BEARS]);
      expect(effectivePriorityPassingMode()).toBe(saved);
      expect(engine.live().priority_passing_modes?.[HUMAN]).toBe(saved);
      expect(usePreferencesStore.getState().priorityPassingMode).toBe(saved);

      // The turn is the player's again: playing on does not run it to its end.
      await dispatchAction(PLAY_FOREST);
      await wait(10_000);
      expect(board()).toMatchObject({ turn_number: 3, active_player: HUMAN });
    },
  );

  it("leaves Auto-pass on outside solo practice, as undo did before", async () => {
    await startGame({ solo: false });
    await dispatchAction(PASS);
    await dispatchAction({ type: "SetPriorityPassingMode", data: { mode: "AutoPass", boundary: 0 } });

    await undoLastAction();
    expect(board().turn_number).toBe(3);
    expect(effectivePriorityPassingMode()).toBe("AutoPass");
    expect(useGameStore.getState().undoHold).toBeNull();
  });

  it("drops an Auto-pass picked before the undo that is still waiting to be sent", async () => {
    await startGame();
    startLoop();
    renderHook(() => useGameplayPreferencesSync());
    await wait(0);
    await dispatchAction(PLAY_FOREST);
    // A play still animating holds up another setting, and the pick waits behind that.
    engine.scriptNext((state) => ({ state, events: [{ type: "LifeChanged", data: { player_id: HUMAN, amount: -1 } }] }));
    void dispatchAction(USE_CRYSTAL_BALL);
    await wait(0);
    usePreferencesStore.setState({ phaseStops: [{ phase: "End", scope: "AllTurns" }] });
    selectPriorityMode("AutoPass");
    expect(useGameStore.getState().priorityModeRequest).toMatchObject({ mode: "AutoPass", sent: false });

    await undoLastAction();
    await wait(10_000);
    // Only the play that was still animating is taken back.
    expect(hand()).toEqual([BEARS]);
    expect(effectivePriorityPassingMode()).toBe("Standard");
    await dispatchAction(USE_CRYSTAL_BALL);
    await wait(10_000);
    expect(board()).toMatchObject({ turn_number: 3, active_player: HUMAN });
  });

  it("waits for the player after an undo even where their settings now pass, and passes again once they play", async () => {
    await startGame();
    startLoop();
    await dispatchAction(PLAY_FOREST);
    await dispatchAction(PASS);
    engine.recommendPassEverywhere();
    await undoLastAction();
    await wait(10_000);
    expect(board()).toMatchObject({ turn_number: 3, active_player: HUMAN });

    await dispatchAction(CAST_BEARS);
    await wait(400);
    expect(board().battlefield).toContain(BEARS);
  });

  it("passes at once with an Auto-pass picked right after the undo", async () => {
    await startGame();
    startLoop();
    renderHook(() => useGameplayPreferencesSync());
    await wait(0);
    await dispatchAction(PLAY_FOREST);
    await dispatchAction(PASS);
    await undoLastAction();
    await wait(1_000);
    expect(board()).toMatchObject({ turn_number: 3, active_player: HUMAN });

    selectPriorityMode("AutoPass");
    await wait(1_000);

    expect(board()).not.toMatchObject({ turn_number: 3, active_player: HUMAN });
  });

  it("passes by the player's own settings again once they pick a passing mode", async () => {
    await startGame();
    startLoop();
    await dispatchAction(PLAY_FOREST);
    await dispatchAction(PASS);
    engine.recommendPassEverywhere();
    await undoLastAction();
    await wait(1_000);
    expect(board()).toMatchObject({ turn_number: 3, active_player: HUMAN });

    selectPriorityMode("SkipLowUseWindows");
    await wait(1_000);

    expect(board()).not.toMatchObject({ turn_number: 3, active_player: HUMAN });
  });

  it("does not hold back the next game, as after New shuffle", async () => {
    await startGame();
    await dispatchAction(PLAY_FOREST);
    await undoLastAction();

    await startGame();
    engine.recommendPassEverywhere();
    startLoop();
    // Any news of the engine makes the loop look again.
    await dispatchAction({ type: "SetPhaseStops", data: { stops: [] } });
    await wait(1_000);

    expect(board()).not.toMatchObject({ turn_number: 3, active_player: HUMAN });
  });

  it("keeps no step of the ring that the player has played on from", async () => {
    await startGame();
    await dispatchAction(PLAY_FOREST);
    await dispatchAction(CAST_BEARS);
    await dispatchAction(USE_CRYSTAL_BALL);
    const [first] = useGameStore.getState().stateHistory;
    await undoLastAction();
    await dispatchAction(USE_CRYSTAL_BALL);

    const holdsFirst = Object.entries(useGameStore.getState())
      .filter(([, value]) => Array.isArray(value) && value.includes(first)).map(([name]) => name);
    expect(holdsFirst).toEqual(["stateHistory"]);
  });

  it("steps back one play for each press, although the app sends its settings again after every undo", async () => {
    await startGame();
    renderHook(() => useGameplayPreferencesSync());
    await wait(0);
    expect(steps()).toBe(0);
    await dispatchAction(PLAY_FOREST);
    await dispatchAction(CAST_BEARS);
    const settingsSent = () => engine.mutateLocal.mock.calls
      .filter(([{ command }]) => command.kind === "action" && command.action.type === "SetPhaseStops").length;
    const sentBefore = settingsSent();

    await undoLastAction();
    await wait(100);
    expect(settingsSent()).toBe(sentBefore + 1);
    expect(hand()).toEqual([BEARS]);

    await undoLastAction();
    await wait(100);
    expect(hand()).toEqual([FOREST_IN_HAND, BEARS]);
    expect(steps()).toBe(0);
  });
});

describe("the practice mark", () => {
  const searched: GameEvent = { type: "PlayerPerformedAction", data: { player_id: HUMAN, action: "SearchedLibrary" } };

  /** Ends the turn, and plays on until the human has drawn for their next one. */
  async function playToNextDraw(): Promise<void> {
    startLoop();
    await dispatchAction(PASS);
    await vi.advanceTimersByTimeAsync(5_000);
    expect(board()).toMatchObject({ turn_number: 5, active_player: HUMAN });
    expect(hand()).toContain(LIBRARY[0]);
  }

  it("is not set by taking back a creature or a land", async () => {
    await startGame();
    await dispatchAction(PLAY_FOREST);
    await dispatchAction(CAST_BEARS);
    await undoLastAction();
    await undoLastAction();

    expect(hand()).toEqual([FOREST_IN_HAND, BEARS]);
    expect(marked()).toBe(false);
  });

  it("is set by undoing past a draw, and later undos leave it set", async () => {
    await startGame();
    await dispatchAction(PLAY_FOREST);
    await playToNextDraw();
    expect(marked()).toBe(false);

    await undoLastAction();
    expect(board().turn_number).toBe(3);
    expect(marked()).toBe(true);

    await undoLastAction();
    expect(hand()).toEqual([FOREST_IN_HAND, BEARS]);
    expect(marked()).toBe(true);
  });

  it("is set by undoing past a search that found nothing, which leaves the library as it was", async () => {
    // The search has an animation, which is not what this is about.
    usePreferencesStore.setState({ animationSpeedMultiplier: 0 });
    await startGame();
    engine.scriptNext((state) => ({ state, events: [searched] }));
    await dispatchAction(USE_CRYSTAL_BALL);
    await dispatchAction(PLAY_FOREST);

    await undoLastAction();
    expect(marked()).toBe(false);

    await undoLastAction();
    expect(marked()).toBe(true);
  });

  it("is set by an undo pressed while the drawn card is still on its way to the hand", async () => {
    await startGame();
    startLoop();
    await dispatchAction(PASS);
    await vi.advanceTimersByTimeAsync(50);
    // The engine has drawn; the store still shows the board before it.
    expect(engine.live().turn_number).toBe(5);
    expect(board().turn_number).toBe(4);

    await undoLastAction();
    expect(board().turn_number).toBe(3);
    expect(marked()).toBe(true);
  });

  it("is set by an undo pressed while a finished search is still being shown", async () => {
    await startGame();
    await dispatchAction(PLAY_FOREST);
    engine.scriptNext((state) => ({
      state, events: [searched, { type: "LifeChanged", data: { player_id: HUMAN, amount: -1 } }],
    }));
    const search = dispatchAction(USE_CRYSTAL_BALL);
    await vi.advanceTimersByTimeAsync(0);
    expect(steps()).toBe(1);

    await undoLastAction();
    expect(marked()).toBe(true);
    await vi.runAllTimersAsync();
    await search;
  });

  it("is not set outside solo practice", async () => {
    await startGame({ solo: false });
    await playToNextDraw();

    await undoLastAction();
    expect(board().turn_number).toBe(3);
    expect(marked()).toBe(false);
  });

  it("is still set after a reload, and not in a rematch", async () => {
    await startGame();
    await playToNextDraw();
    await undoLastAction();
    expect(marked()).toBe(true);
    const saved = { state: engine.live() };

    // A reload starts from an empty store and the saved game.
    useGameStore.getState().reset();
    expect(marked()).toBe(false);
    useGameStore.getState().setGameMode("ai");
    await useGameStore.getState().resumeGame(GAME, goldfishEngine().adapter, saved);
    expect(marked()).toBe(true);

    await useGameStore.getState().initGame("rematch", goldfishEngine().adapter);
    expect(marked()).toBe(false);
    await useGameStore.getState().resumeGame("another-game", goldfishEngine().adapter, saved);
    expect(marked()).toBe(false);
  });
});
