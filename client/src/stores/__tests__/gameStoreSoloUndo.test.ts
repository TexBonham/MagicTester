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
  // The AI seat's shortest wait, 500 ms.
  vi.spyOn(Math, "random").mockReturnValue(0);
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
    ["a dialog", (action: GameAction) => useGameStore.getState().dispatch(action)],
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
    ["before the opponent acts", 0],
    ["after the opponent's play", 500],
  ])("returns to the player's last decision %s, and stays there", async (_when, elapsed) => {
    await startGame();
    startLoop();
    renderHook(() => useGameplayPreferencesSync());
    await wait(0);
    await dispatchAction(PLAY_FOREST);
    await dispatchAction(PASS);
    await wait(elapsed);
    expect(board().active_player).toBe(OPPONENT);
    expect(board().phase).toBe(elapsed === 0 ? "PreCombatMain" : "End");

    await undoLastAction();
    const decision = board();
    expect(decision).toMatchObject({ turn_number: 3, active_player: HUMAN, priority_player: HUMAN });
    expect(decision.battlefield).toContain(FOREST_IN_HAND);

    // Long enough for the opponent's turn, had anything passed again.
    await wait(10_000);
    expect(board()).toEqual(decision);
    expect(engine.live()).toEqual(decision);
  });

  it("steps back one play for each press, although the app sends its settings again after every undo", async () => {
    await startGame();
    renderHook(() => useGameplayPreferencesSync());
    await wait(0);
    expect(steps()).toBe(0);
    await dispatchAction(PLAY_FOREST);
    await dispatchAction(CAST_BEARS);
    const settingsSent = () => engine.adapter.mutateLocal.mock.calls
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
    await vi.advanceTimersByTimeAsync(1_000);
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
