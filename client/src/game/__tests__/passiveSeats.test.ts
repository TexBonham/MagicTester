/**
 * Solo practice plays its do-nothing opponents by one engine call at a time. The games here run on the
 * path a solo game really takes (`goldfishEngine`, the store, the dispatch pipeline and both
 * controllers); what the engine does in such a call is tested where it does it, in engine-wasm.
 */
import { cleanup, renderHook } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { normalizeEvents } from "../../animation/eventNormalizer";
import type { AiProposalSubmission, GameAction, GameEvent, GameState } from "../../adapter/types";
import { useGameplayPreferencesSync } from "../../hooks/useGameplayPreferencesSync";
import { loadGameForRecovery, saveOwnedLocalGame } from "../../services/gamePersistence";
import { useAppNotificationStore } from "../../stores/appToastStore";
import { selectPriorityMode } from "../../stores/effectivePriorityPassingMode";
import { useGameStore } from "../../stores/gameStore";
import { usePreferencesStore } from "../../stores/preferencesStore";
import { newCardGestureHoldOwner, useUiStore } from "../../stores/uiStore";
import { BEARS, FOREST_IN_HAND, HUMAN, LIBRARY, OPPONENT, goldfishEngine } from "../../test/helpers/goldfishEngine";
import { holdAutomaticPass } from "../automaticPassHold";
import { createGameLoopController, type GameLoopController } from "../controllers/gameLoopController";
import { abandonPendingDispatches, dispatchAction, undoLastAction } from "../dispatch";

vi.mock("../../services/gamePersistence", async (importOriginal) => ({
  ...await importOriginal<typeof import("../../services/gamePersistence")>(),
  loadCheckpoints: vi.fn().mockResolvedValue([]),
  loadGameForRecovery: vi.fn(),
  saveOwnedLocalGame: vi.fn().mockResolvedValue(true),
}));
// `debugLog` writes into the game log.
vi.mock("../debugLog", () => ({ debugLog: vi.fn() }));

const GAME = "solo-game";
const PLAY_FOREST: GameAction = { type: "PlayLand", data: { object_id: FOREST_IN_HAND, card_id: FOREST_IN_HAND } };
const CAST_BEARS: GameAction = { type: "CastSpell", data: { object_id: BEARS, card_id: BEARS, targets: [] } };
const PASS: GameAction = { type: "PassPriority" };

let engine: ReturnType<typeof goldfishEngine>;
let loop: GameLoopController | undefined;

async function startGame({ solo = true, difficulty = "Passive" }: { solo?: boolean; difficulty?: string } = {}): Promise<void> {
  engine = goldfishEngine();
  const store = useGameStore.getState();
  store.setGameMode("ai");
  useGameStore.setState({ soloPractice: solo });
  await expect(store.initGame(GAME, engine.adapter)).resolves.toBe("installed");
  startLoop(difficulty);
}

function startLoop(difficulty = "Passive"): void {
  loop = createGameLoopController({ mode: "ai", playerCount: 2, aiSeats: [{ playerId: OPPONENT, difficulty }] });
  loop.start();
}

/** Lets the opponents and the automatic passes run. */
const wait = (ms: number) => vi.advanceTimersByTimeAsync(ms);

function board(): GameState {
  const { gameState } = useGameStore.getState();
  if (!gameState) throw new Error("No board is shown");
  return gameState;
}

/** The kinds of what the engine was sent since the last look. */
function sent(): string[] {
  const kinds = engine.mutateLocal.mock.calls.map(([{ command }]) =>
    command.kind === "action" ? command.action.type : command.kind);
  engine.mutateLocal.mockClear();
  return kinds;
}

const MY_NEXT_TURN = { turn_number: 5, active_player: HUMAN, priority_player: HUMAN };

beforeEach(() => {
  vi.useFakeTimers();
  localStorage.clear();
  vi.mocked(saveOwnedLocalGame).mockClear();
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

describe("the do-nothing opponents of solo practice", () => {
  it("take their turns in one engine call, with one board, one checkpoint and one save", async () => {
    await startGame();
    await dispatchAction(PASS);
    sent();
    const boards = vi.fn();
    const unsubscribe = useGameStore.subscribe((state) => state.gameState, boards);
    vi.mocked(engine.adapter.captureLocalCheckpoint!).mockClear();
    vi.mocked(saveOwnedLocalGame).mockClear();

    await wait(5_000);
    unsubscribe();

    expect(sent()).toEqual(["seats"]);
    expect(engine.passiveSeats).toHaveBeenLastCalledWith({ kind: "seats", seats: [OPPONENT], playerPasses: "whereRecommended" });
    expect(board()).toMatchObject(MY_NEXT_TURN);
    expect(board()).toEqual(engine.live());
    expect(board().players[HUMAN].hand).toContain(LIBRARY[0]);
    expect(boards).toHaveBeenCalledTimes(1);
    expect(engine.adapter.captureLocalCheckpoint).toHaveBeenCalledTimes(1);
    expect(saveOwnedLocalGame).toHaveBeenCalledTimes(1);
    expect(engine.adapter.getAiActionProposal).not.toHaveBeenCalled();
  });

  it("pass after the player's own automatic pass in the same call", async () => {
    await startGame();
    await dispatchAction(CAST_BEARS);
    sent();
    await wait(1_000);

    expect(sent()).toEqual(["seats"]);
    expect(board().battlefield).toContain(BEARS);
    expect(board()).toMatchObject({ turn_number: 3, active_player: HUMAN });
  });

  it.each([
    ["in any other game", { solo: false }],
    ["when an opponent plays its cards", { difficulty: "Medium" }],
  ])("take single steps %s", async (_when, game) => {
    await startGame(game);
    await dispatchAction(PASS);
    sent();
    await wait(5_000);

    expect(sent()).toEqual(["proposal", "PassPriority"]);
    expect(board()).toMatchObject(MY_NEXT_TURN);
  });

  it("have every event and log entry of the call shown, in order, and the player's turn announced last", async () => {
    const events: GameEvent[] = [
      { type: "TurnStarted", data: { player_id: OPPONENT, turn_number: 4 } },
      { type: "LifeChanged", data: { player_id: OPPONENT, amount: -1 } },
      { type: "TurnStarted", data: { player_id: HUMAN, turn_number: 5 } },
    ];
    await startGame();
    await dispatchAction(PASS);
    const announced = vi.spyOn(useUiStore.getState(), "flashTurnBanner");
    engine.passiveSeats.mockImplementationOnce(() => {
      engine.become((state) => ({ ...state, ...MY_NEXT_TURN, waiting_for: { type: "Priority", data: { player: HUMAN } } }));
      return { status: "applied", result: { events, log_entries: [] } };
    });

    await wait(10);
    expect(engine.live()).toMatchObject(MY_NEXT_TURN);
    expect(board()).toMatchObject({ turn_number: 4 });
    expect(announced).not.toHaveBeenCalled();

    await wait(10_000);
    expect(useGameStore.getState().eventHistory.slice(-3)).toEqual(events);
    expect(announced).toHaveBeenCalledTimes(1);
    expect(announced.mock.calls[0][2]).toBe(true);
    expect(board()).toMatchObject(MY_NEXT_TURN);
  });
});

it("shows the land of every opponent from the events of one call, each in a step of its own and in order", () => {
  const land = (player: number) => 100 + player;
  const events = [1, 2, 3].flatMap((player): GameEvent[] => [
    { type: "TurnStarted", data: { player_id: player, turn_number: 3 + player } },
    { type: "PhaseChanged", data: { phase: "PreCombatMain" } },
    { type: "ZoneChanged", data: { object_id: land(player), from: "Hand", to: "Battlefield" } },
    { type: "LandPlayed", data: { object_id: land(player), player_id: player } } as GameEvent,
  ]);

  const shown = normalizeEvents(events).map(({ effects }) =>
    effects.flatMap(({ event }) => (event.type === "ZoneChanged" ? [event.data.object_id] : [])));

  expect(shown.filter((lands) => lands.length > 0)).toEqual([[land(1)], [land(2)], [land(3)]]);
});

describe("the player's windows during such a call", () => {
  it.each([
    ["a card is in their hand", () => useUiStore.setState({ cardGestureHoldOwners: new Set([newCardGestureHoldOwner()]) })],
    ["a press is on its way", () => { releases.push(holdAutomaticPass()); }],
    ["Full Control is picked and not sent yet", () => usePreferencesStore.setState({ priorityPassingMode: "FullControl" })],
    ["an undo has given them back", () => useGameStore.setState(({ gameSessionGeneration }) => ({ undoHold: gameSessionGeneration }))],
  ])("stay open while %s", async (_why, hold) => {
    await startGame();
    await dispatchAction(PASS);
    hold();
    await wait(50);

    expect(engine.passiveSeats).toHaveBeenLastCalledWith(expect.objectContaining({ playerPasses: "held" }));
    // The opponent has played its land; its end step is the player's to pass.
    expect(engine.live()).toMatchObject({ active_player: OPPONENT, priority_player: HUMAN, phase: "End" });
  });

  const releases: (() => void)[] = [];
  afterEach(() => {
    releases.splice(0).forEach((release) => release());
    useUiStore.setState(useUiStore.getInitialState());
  });

  it("follow a setting that was changed before the call", async () => {
    renderHook(() => useGameplayPreferencesSync());
    await startGame();
    await wait(0);
    selectPriorityMode("AutoPass");
    await wait(5_000);

    const order = sent();
    expect(order.indexOf("SetPriorityPassingMode")).toBeLessThan(order.indexOf("seats"));
    // Auto-pass lasts until the player's next turn.
    expect(board()).toMatchObject(MY_NEXT_TURN);
  });
});

describe("undo around such a call", () => {
  /** The board as the player remembers it. */
  const remembered = ({ turn_number, active_player, phase, battlefield, players }: GameState) =>
    ({ turn_number, active_player, phase, battlefield, hand: players[HUMAN].hand, library: players[HUMAN].library });

  /** The undone board stays: nothing plays on from it by itself. */
  async function expectToStayAt(decision: GameState): Promise<void> {
    expect(remembered(board())).toEqual(remembered(decision));
    await wait(10_000);
    expect(remembered(board())).toEqual(remembered(decision));
    expect(engine.live()).toEqual(board());
  }

  it("lands on the player's last decision, and the call has added no step to take back", async () => {
    await startGame();
    await dispatchAction(PLAY_FOREST);
    await dispatchAction(CAST_BEARS);
    await wait(1_000);
    const decision = board();
    const steps = useGameStore.getState().stateHistory.length;
    await dispatchAction(PASS);
    await wait(5_000);
    expect(board()).toMatchObject(MY_NEXT_TURN);
    expect(useGameStore.getState().stateHistory).toHaveLength(steps + 1);

    await undoLastAction();
    await expectToStayAt(decision);
  });

  it("waits for a call that is under way, and lands where it would have without it", async () => {
    await startGame();
    await dispatchAction(PLAY_FOREST);
    const decision = board();
    await dispatchAction(PASS);
    const finish = engine.keepBusy();
    sent();
    await wait(0);
    expect(sent()).toEqual(["seats"]);

    const undone = undoLastAction();
    await wait(1_000);
    expect(useGameStore.getState().pendingUndoId).not.toBeNull();
    expect(board().turn_number).toBe(4);

    finish();
    await wait(1_000);
    await undone;
    await expectToStayAt(decision);
  });
});

/** The game as it was last saved. */
function lastSave(): { state: GameState } {
  const saved = vi.mocked(saveOwnedLocalGame).mock.lastCall![1];
  return (typeof saved === "string" ? JSON.parse(saved) : saved) as { state: GameState };
}

describe("a reload around such a call", () => {
  async function reload(saved: { state: GameState }): Promise<void> {
    loop?.dispose();
    abandonPendingDispatches();
    useGameStore.getState().reset();
    engine = goldfishEngine();
    useGameStore.getState().setGameMode("ai");
    useGameStore.setState({ soloPractice: true });
    await useGameStore.getState().resumeGame(GAME, engine.adapter, saved);
    startLoop();
  }

  it("continues where the last call ended", async () => {
    await startGame();
    await dispatchAction(PASS);
    await wait(5_000);
    const before = board();

    await reload(lastSave());
    expect(board()).toMatchObject({ turn_number: before.turn_number, active_player: HUMAN });
    expect(board().players[HUMAN].hand).toEqual(before.players[HUMAN].hand);
  });

  it("plays the opponents' turns again when it came during the call", async () => {
    await startGame();
    await dispatchAction(PASS);
    engine.keepBusy();
    await wait(1_000);

    await reload(lastSave());
    expect(board()).toMatchObject({ turn_number: 4, active_player: OPPONENT });
    await wait(5_000);
    expect(board()).toMatchObject(MY_NEXT_TURN);
  });
});

describe("when the engine plays nothing in such a call", () => {
  it.each<[string, () => AiProposalSubmission]>([
    ["has nothing to play", () => ({ status: "stale", reason: "nothing_to_play" })],
    ["refuses the first step", () => ({
      status: "rejected", rejection: { code: "INVALID_ACTION", message: "no", related_object_ids: [] },
    } as unknown as AiProposalSubmission)],
  ])("the single step takes over where it %s, and the next decision tries a call again", async (_how, answer) => {
    await startGame();
    await dispatchAction(PASS);
    sent();
    engine.passiveSeats.mockImplementationOnce(answer);

    await wait(5_000);
    expect(sent()).toEqual(["seats", "proposal", "seats"]);
    expect(board()).toMatchObject(MY_NEXT_TURN);
    expect(useAppNotificationStore.getState().notification).toBeNull();
  });

  it("the restored game goes on in single steps where the engine crashed in the call", async () => {
    vi.mocked(loadGameForRecovery).mockImplementation(async () => lastSave());
    await startGame();
    await dispatchAction(PASS);
    sent();
    engine.passiveSeats.mockImplementation(engine.crash);

    await wait(5_000);
    expect(sent()).toEqual(["seats", "proposal", "PassPriority"]);
    expect(board()).toMatchObject(MY_NEXT_TURN);
    expect(board()).toEqual(engine.live());
  });
});
