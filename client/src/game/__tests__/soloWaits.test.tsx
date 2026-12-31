/**
 * The player never waits for animations: a click ends what still plays and is carried out on the
 * finished board, and in solo practice everything one action sets off is shown in under half a second.
 *
 * The games run on the path a solo game really takes: an owned local engine (`goldfishEngine`), the
 * store, the dispatch pipeline, the Director's clock, the automatic passes and the AI seat.
 */
import { act, cleanup, render, renderHook } from "@testing-library/react";
import { createRef } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { GameAction, GameEvent, GameState, InteractionSubmission, ObjectAction } from "../../adapter/types";
import { audioManager } from "../../audio/AudioManager";
import { defaultPacingMultipliers } from "../../animation/types";
import { AnimationOverlay } from "../../components/animation/AnimationOverlay";
import { useGameDispatch } from "../../hooks/useGameDispatch";
import { useKeyboardShortcuts } from "../../hooks/useKeyboardShortcuts";
import { useAnimationStore } from "../../stores/animationStore";
import { useGameStore } from "../../stores/gameStore";
import { usePreferencesStore } from "../../stores/preferencesStore";
import { useUiStore } from "../../stores/uiStore";
import { gameObjectFactory } from "../../test/factories/gameObjectFactory";
import { buildStackEntry, waitingForFactory } from "../../test/factories/gameStateFactory";
import {
  BEARS, CRYSTAL_BALL, FOREST_IN_HAND, HUMAN, LANDS, LIBRARY, OPPONENT, goldfishEngine,
} from "../../test/helpers/goldfishEngine";
import { resetStackThroughput } from "../../utils/stackThroughput";
import { createGameLoopController, type GameLoopController } from "../controllers/gameLoopController";
import {
  abandonPendingDispatches, dispatchAction, dispatchActionWithOutcome, dispatchAiActionProposal, dispatchInteraction,
  dispatchPassTurnInteraction, isDispatchIdle, undoLastAction,
} from "../dispatch";
import { dispatchPassTurn } from "../passTurnRequest";

vi.mock("../../services/gamePersistence", async (importOriginal) => ({
  ...await importOriginal<typeof import("../../services/gamePersistence")>(),
  loadCheckpoints: vi.fn().mockResolvedValue([]),
  saveOwnedLocalGame: vi.fn().mockResolvedValue(true),
}));
vi.mock("../debugLog", () => ({ debugLog: vi.fn() }));

const PLAY_FOREST: GameAction = { type: "PlayLand", data: { object_id: FOREST_IN_HAND, card_id: FOREST_IN_HAND } };
const CAST_BEARS: GameAction = { type: "CastSpell", data: { object_id: BEARS, card_id: BEARS, targets: [] } };
const USE_CRYSTAL_BALL: GameAction = { type: "ActivateAbility", data: { source_id: CRYSTAL_BALL, ability_index: 0 } };
const USE_CRYSTAL_BALL_AGAIN: GameAction = { type: "ActivateAbility", data: { source_id: CRYSTAL_BALL, ability_index: 1 } };
const PASS: GameAction = { type: "PassPriority" };
const TAP_LANDS = LANDS.map((source_id): GameAction => ({ type: "ActivateAbility", data: { source_id, ability_index: 0 } }));
const END_TURN: GameAction = { type: "SetAutoPass", data: { mode: { type: "UntilTurnBoundary", until: "EndOfCurrentTurn" } } };
const STOPS: GameAction = { type: "SetPhaseStops", data: { stops: [] } };

const SWARMS = 6;
const FIRST_TRIGGER = 100;
const FIRST_TOKEN = 200;

let engine: ReturnType<typeof goldfishEngine>;
let loop: GameLoopController | undefined;

async function startGame({ solo = true, withLoop = false }: { solo?: boolean; withLoop?: boolean } = {}): Promise<void> {
  engine = goldfishEngine();
  engine.offer(USE_CRYSTAL_BALL, USE_CRYSTAL_BALL_AGAIN, ...TAP_LANDS);
  const store = useGameStore.getState();
  store.setGameMode("ai");
  useGameStore.setState({ soloPractice: solo, aiSeatIds: [OPPONENT] });
  await expect(store.initGame("solo-waits", engine.adapter)).resolves.toBe("installed");
  if (withLoop) {
    loop = createGameLoopController({ mode: "ai", playerCount: 2, aiSeats: [{ playerId: OPPONENT, difficulty: "Passive" }] });
    loop.start();
  }
}

function KeyboardHarness() {
  useKeyboardShortcuts();
  return null;
}

function board(): GameState {
  const { gameState } = useGameStore.getState();
  if (!gameState) throw new Error("No board is shown");
  return gameState;
}

const tokensOn = (state: GameState) => state.battlefield.filter((id) => id >= FIRST_TOKEN).length;
const wait = (ms: number) => act(() => vi.advanceTimersByTimeAsync(ms).then(() => undefined));
/** How often the engine was sent this action. */
const sent = (action: GameAction) => engine.mutateLocal.mock.calls
  .filter(([{ command }]) => command.kind === "action" && JSON.stringify(command.action) === JSON.stringify(action)).length;
const lifeLoss = (amount: number): GameEvent => ({ type: "LifeChanged", data: { player_id: OPPONENT, amount: -amount } });
/** Cards that turn over right after one another share a step; after something else, one is a step of its own. */
const turnedOver = (object_id: number): GameEvent => ({ type: "Transformed", data: { object_id } });

/** The next action moves the game to turn `turn` and causes `events`. */
function plays(turn: number, ...events: GameEvent[]): void {
  engine.scriptNext((state) => ({ state: { ...state, turn_number: turn }, events }));
}

/** The next land triggers `SWARMS` Scute Swarms, and each pass after it resolves one: a token enters. */
function landfallNext(): void {
  engine.scriptNext((state) => ({
    state: {
      ...state,
      stack: Array.from({ length: SWARMS }, (_, index) => buildStackEntry({
        id: FIRST_TRIGGER + index,
        source_id: CRYSTAL_BALL,
        controller: HUMAN,
        kind: { type: "TriggeredAbility", data: { source_id: CRYSTAL_BALL, ability: { targets: [] } } },
      } as Parameters<typeof buildStackEntry>[0])),
    },
    events: [{ type: "LandPlayed", data: { object_id: FOREST_IN_HAND, player_id: HUMAN, from_zone: "Hand" } }],
  }));
}

function resolvesTokenNext(index: number): void {
  const token = FIRST_TOKEN + index;
  engine.scriptNext((state) => ({
    state: {
      ...state,
      stack: state.stack.slice(0, -1),
      battlefield: [...state.battlefield, token],
      objects: { ...state.objects, [token]: gameObjectFactory.withId(token).named("Scute Swarm").build({ zone: "Battlefield" }) },
    },
    events: [
      { type: "ZoneChanged", data: { object_id: token, from: null, to: "Battlefield" } },
      { type: "TokenCreated", data: { object_id: token, name: "Scute Swarm", source_id: CRYSTAL_BALL } },
      { type: "EffectResolved", data: { kind: "CopyTokenOf", source_id: CRYSTAL_BALL } },
      { type: "StackResolved", data: { object_id: state.stack.at(-1)!.id } },
    ],
  }));
}

/** How long it takes until the page is at rest and `done` holds, in steps of 5 ms. */
async function timeUntil(done: () => boolean, limitMs = 30_000): Promise<number> {
  for (let elapsed = 0; elapsed <= limitMs; elapsed += 5) {
    if (done() && isDispatchIdle()) return elapsed;
    await wait(5);
  }
  throw new Error(`Not done after ${limitMs} ms`);
}

/** The sounds of the steps, in the order they were played. */
function listen(): string[] {
  const heard: string[] = [];
  vi.spyOn(audioManager, "playSfx").mockImplementation((kind) => { heard.push(kind); });
  vi.spyOn(audioManager, "playSfxForStep").mockImplementation((effects) => {
    heard.push(...effects.filter(({ displayOnly }) => !displayOnly).map(({ event }) => event.type));
  });
  return heard;
}

beforeEach(() => {
  vi.useFakeTimers();
  localStorage.clear();
  resetStackThroughput();
  usePreferencesStore.setState({
    animationSpeedMultiplier: 1, pacingMultipliers: defaultPacingMultipliers(), priorityPassingMode: "Standard", phaseStops: [],
  });
  abandonPendingDispatches();
  useGameStore.getState().reset();
});

afterEach(() => {
  cleanup();
  loop?.dispose();
  loop = undefined;
  abandonPendingDispatches();
  useGameStore.getState().reset();
  useAnimationStore.getState().clearQueue();
  useUiStore.getState().resetTurnBanner();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  vi.useRealTimers();
});

describe("a click on a card while the engine is still at work, in solo practice", () => {
  /** What a card offers has an id of its own, as the real engine writes it; the same legal action has none. */
  const offer = (action: GameAction): ObjectAction[] =>
    [{ ...action, interactionActionId: "a1f0" as ObjectAction["interactionActionId"] }];

  it("is carried out when the board that comes still offers it", async () => {
    await startGame();
    engine.offer(CAST_BEARS);
    engine.offerByCard(() => ({ [BEARS]: offer(CAST_BEARS) }));
    const answer = engine.keepBusy();
    const land = dispatchActionWithOutcome(PLAY_FOREST);
    const spell = dispatchActionWithOutcome(offer(CAST_BEARS)[0]);
    answer();
    await wait(0);

    await expect(land).resolves.toEqual({ status: "applied" });
    await expect(spell).resolves.toEqual({ status: "applied" });
    expect(board().stack).toHaveLength(1);
  });

  it("is dropped as before in every other game", async () => {
    await startGame({ solo: false });
    engine.offer();
    engine.offerByCard(() => ({ [BEARS]: offer(CAST_BEARS) }));
    const answer = engine.keepBusy();
    void dispatchAction(PLAY_FOREST);
    const spell = dispatchActionWithOutcome(offer(CAST_BEARS)[0]);
    answer();
    await wait(0);

    await expect(spell).resolves.toEqual({ status: "superseded", cause: "queue-dropped" });
    expect(sent(CAST_BEARS)).toBe(0);
  });

  it("is dropped when the card no longer offers it", async () => {
    await startGame();
    const answer = engine.keepBusy();
    void dispatchAction(PLAY_FOREST);
    const spell = dispatchActionWithOutcome(offer(CAST_BEARS)[0]);
    engine.offer();
    answer();
    await wait(0);

    await expect(spell).resolves.toEqual({ status: "superseded", cause: "queue-dropped" });
    expect(board().stack).toHaveLength(0);
  });
});

describe.each([
  ["solo practice", true],
  ["another game against the computer", false],
])("a click while an earlier action still plays, in %s", (_game, solo) => {
  it("ends the animations, shows the finished board, and is carried out on that board, once", async () => {
    await startGame({ solo });
    plays(4, lifeLoss(1), turnedOver(1), turnedOver(2));
    const first = dispatchActionWithOutcome(USE_CRYSTAL_BALL);
    await wait(20);
    expect(useAnimationStore.getState().activeStep).not.toBeNull();
    expect(board().turn_number).toBe(3);

    const shown: number[] = [];
    const stop = useGameStore.subscribe(({ gameState }, previous) => {
      if (gameState && gameState !== previous.gameState) shown.push(gameState.turn_number);
    });
    plays(5);
    const click = dispatchActionWithOutcome(USE_CRYSTAL_BALL_AGAIN);
    await wait(0);
    stop();

    await expect(first).resolves.toEqual({ status: "applied" });
    await expect(click).resolves.toEqual({ status: "applied" });
    expect(shown).toEqual([4, 5]);
    expect(sent(USE_CRYSTAL_BALL_AGAIN)).toBe(1);
    expect(isDispatchIdle()).toBe(true);
    await wait(10_000);
    expect(board().turn_number).toBe(5);
    expect(sent(USE_CRYSTAL_BALL_AGAIN)).toBe(1);
  });

  it("is dropped when the finished board no longer allows it", async () => {
    await startGame({ solo });
    plays(4, lifeLoss(1));
    const first = dispatchAction(USE_CRYSTAL_BALL);
    await wait(20);
    engine.offer();
    // The board on its way was read before; the one after it is the one that offers nothing.
    const click = dispatchActionWithOutcome(PLAY_FOREST);
    await wait(0);

    await first;
    await expect(click).resolves.toEqual({ status: "superseded", cause: "queue-dropped" });
    expect(board().turn_number).toBe(4);
    expect(sent(PLAY_FOREST)).toBe(0);
  });

  it("never passes on a prompt the finished board has replaced", async () => {
    await startGame({ solo });
    engine.offer(PASS);
    plays(4, lifeLoss(1));
    const first = dispatchAction(USE_CRYSTAL_BALL);
    await wait(20);

    const click = dispatchActionWithOutcome(PASS);
    await wait(0);

    await first;
    await expect(click).resolves.toEqual({ status: "superseded", cause: "queue-dropped" });
    expect(board().turn_number).toBe(4);
    expect(sent(PASS)).toBe(0);
  });

  it("counts once when the same thing is clicked twice, and ends the animations", async () => {
    await startGame({ solo });
    plays(4, lifeLoss(1));
    const first = dispatchActionWithOutcome(USE_CRYSTAL_BALL);
    await wait(20);

    const again = dispatchActionWithOutcome(USE_CRYSTAL_BALL);
    await wait(0);

    await expect(first).resolves.toEqual({ status: "applied" });
    await expect(again).resolves.toEqual({ status: "superseded", cause: "duplicate" });
    expect(sent(USE_CRYSTAL_BALL)).toBe(1);
    expect(board().turn_number).toBe(4);
  });

  /** An earlier action plays; the player clicks after 20 ms, and ends it. */
  async function clickWhileAnotherPlays(click: () => unknown): Promise<void> {
    await startGame({ solo });
    plays(4, lifeLoss(1));
    void dispatchAction(USE_CRYSTAL_BALL_AGAIN);
    await wait(20);
    expect(useAnimationStore.getState().activeStep).not.toBeNull();
    void click();
    await wait(0);
    expect(board().turn_number).toBeGreaterThanOrEqual(4);
  }

  it("counts a double click once, although the first click has brought a new prompt by the second", async () => {
    const click = () => dispatchActionWithOutcome(USE_CRYSTAL_BALL);
    await clickWhileAnotherPlays(click);
    expect(sent(USE_CRYSTAL_BALL)).toBe(1);

    await wait(120);
    expect(isDispatchIdle()).toBe(true);
    await expect(click()).resolves.toEqual({ status: "superseded", cause: "duplicate" });
    expect(sent(USE_CRYSTAL_BALL)).toBe(1);

    // Later it is a click of its own.
    await wait(200);
    await expect(click()).resolves.toEqual({ status: "applied" });
    expect(sent(USE_CRYSTAL_BALL)).toBe(2);
  });

  it("counts a double click once that began before the earlier action had anything to show", async () => {
    await startGame({ solo });
    plays(4, lifeLoss(1));
    void dispatchAction(USE_CRYSTAL_BALL_AGAIN);
    void dispatchAction(USE_CRYSTAL_BALL);
    await wait(120);
    expect(isDispatchIdle()).toBe(true);
    void dispatchAction(USE_CRYSTAL_BALL);
    await wait(0);
    expect(sent(USE_CRYSTAL_BALL)).toBe(1);
  });

  it("does not pass at the second click of a double click whose first was too late to pass", async () => {
    const click = () => dispatchActionWithOutcome(PASS);
    await clickWhileAnotherPlays(click);
    await wait(120);
    await expect(click()).resolves.toEqual({ status: "superseded", cause: "duplicate" });
    expect(sent(PASS)).toBe(0);

    await wait(200);
    await expect(click()).resolves.toEqual({ status: "applied" });
    expect(sent(PASS)).toBe(1);
  });

  it("does not end the next turn too when Pass turn is double-clicked on Fewer stops", async () => {
    const offer = (turn: number) => ({ interactionId: `turn-${turn}`, response: { type: "choose", data: { choiceId: "pass-turn" } } }) as InteractionSubmission;
    const playsWithOffer = (turn: number, ...events: GameEvent[]) => engine.scriptNext((state) => ({
      state: { ...state, turn_number: turn, derived: { ...state.derived!, pass_turn_submission: offer(turn) } }, events,
    }));
    const click = () => dispatchPassTurnInteraction(useGameStore.getState().gameState!.derived!.pass_turn_submission!);
    const passed = () => engine.mutateLocal.mock.calls.filter(([{ command }]) => command.kind === "interaction").length;
    await startGame({ solo });
    Object.assign(engine.adapter, { submitInteraction: vi.fn() });
    playsWithOffer(4);
    await dispatchAction(USE_CRYSTAL_BALL_AGAIN);
    playsWithOffer(5, lifeLoss(1));
    void dispatchAction(USE_CRYSTAL_BALL_AGAIN);
    await wait(20);

    // The first is dropped with the offer it answered, the second answers the new offer.
    void click();
    await wait(120);
    expect(board().turn_number).toBe(5);
    void click();
    await wait(0);
    expect(passed()).toBe(0);

    await wait(300);
    void click();
    await wait(0);
    expect(passed()).toBe(1);
  });

  describe("End turn", () => {
    const WRATH = 50;
    /** The next action brings an opponent's spell and gives the player priority over it. */
    const bringsOpponentsSpell = (...events: GameEvent[]) => engine.scriptNext((state) => ({
      state: { ...state, stack: [...state.stack, buildStackEntry({ id: WRATH, source_id: WRATH, controller: OPPONENT })] }, events,
    }));

    it("is carried out once when it is pressed right after a land", async () => {
      await startGame({ solo });
      const land = dispatchActionWithOutcome(PLAY_FOREST);
      void dispatchPassTurn();
      await wait(0);

      await expect(land).resolves.toEqual({ status: "applied" });
      expect(sent(END_TURN)).toBe(1);
      expect(board()).toMatchObject({ turn_number: 4, active_player: OPPONENT });
      expect(board().battlefield).toContain(FOREST_IN_HAND);
    });

    it("waits for the creature that was just cast, and then ends the turn", async () => {
      await startGame({ solo });
      void dispatchAction(CAST_BEARS);
      void dispatchPassTurn();
      await wait(0);

      expect(sent(END_TURN)).toBe(1);
      expect(board()).toMatchObject({ turn_number: 4, active_player: OPPONENT, stack: [] });
      expect(board().battlefield).toContain(BEARS);
    });

    it("ends the animations of the last action, and is not lost with them", async () => {
      await startGame({ solo });
      engine.scriptNext((state) => ({ state: { ...state, lands_played_this_turn: 1 }, events: [lifeLoss(1), turnedOver(1)] }));
      void dispatchAction(PLAY_FOREST);
      await wait(20);
      expect(useAnimationStore.getState().activeStep).not.toBeNull();

      void dispatchPassTurn();
      await wait(0);
      expect(sent(END_TURN)).toBe(1);
      expect(board().turn_number).toBe(4);
    });

    it("is one End turn when it is double-clicked", async () => {
      await startGame({ solo });
      engine.scriptNext((state) => ({ state: { ...state, lands_played_this_turn: 1 }, events: [lifeLoss(1)] }));
      void dispatchAction(PLAY_FOREST);
      await wait(20);
      void dispatchPassTurn();
      await wait(120);
      void dispatchPassTurn();
      await wait(0);
      expect(sent(END_TURN)).toBe(1);
    });

    it("never passes over an opponent's spell that has arrived in the meantime, and the next press counts", async () => {
      await startGame({ solo });
      bringsOpponentsSpell(lifeLoss(1));
      void dispatchAction(USE_CRYSTAL_BALL);
      await wait(20);
      void dispatchPassTurn();
      await wait(120);
      expect(board().stack.map(({ id }) => id)).toEqual([WRATH]);
      expect(sent(END_TURN)).toBe(0);

      // The second click of a double click: nobody can have seen the spell and answered it in that time.
      void dispatchPassTurn();
      await wait(0);
      expect(sent(END_TURN)).toBe(0);

      await wait(200);
      void dispatchPassTurn();
      await wait(0);
      expect(sent(END_TURN)).toBe(1);
    });

    it.each([
      ["the player has something else to answer", (state: GameState) => ({
        ...state, waiting_for: waitingForFactory.searchChoice({ player: HUMAN, cards: LIBRARY }).build(),
      })],
      ["the engine refuses it", (state: GameState) => ({
        ...state, derived: { ...state.derived!, auto_pass_refusal: "ShortenedShortcut" as const },
      })],
    ])("is dropped when %s, and does not make the next press a double click", async (_when, next) => {
      await startGame({ solo });
      engine.scriptNext((state) => ({ state: next(state), events: [lifeLoss(1)] }));
      void dispatchAction(USE_CRYSTAL_BALL);
      await wait(20);
      void dispatchPassTurn();
      await wait(120);
      expect(sent(END_TURN)).toBe(0);

      void dispatchPassTurn();
      await wait(0);
      expect(sent(END_TURN)).toBe(1);
    });

    it.each([
      ["", [lifeLoss(1)]],
      [" with nothing to show for it", []],
    ])("does not end the turn that has begun in the meantime%s, and the next press counts", async (_how, events) => {
      await startGame({ solo });
      plays(9, ...events);
      const answer = engine.keepBusy();
      void dispatchAction(USE_CRYSTAL_BALL);
      await wait(20);
      answer();
      if (events.length > 0) await wait(20);
      void dispatchPassTurn();
      await wait(120);
      expect(board().turn_number).toBe(9);
      expect(sent(END_TURN)).toBe(0);

      // The second click of a double click: the player has not seen the new turn yet.
      void dispatchPassTurn();
      await wait(0);
      expect(sent(END_TURN)).toBe(0);

      await wait(200);
      void dispatchPassTurn();
      await wait(0);
      expect(sent(END_TURN)).toBe(1);
    });

    it("passes nothing more while Enter is held down, although an opponent's spell has come", async () => {
      await startGame({ solo });
      render(<KeyboardHarness />);
      const press = (repeat: boolean) => window.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", code: "Enter", repeat, cancelable: true }));
      bringsOpponentsSpell();
      press(false);
      await wait(500);
      expect(sent(END_TURN)).toBe(1);
      expect(board().stack.map(({ id }) => id)).toEqual([WRATH]);

      for (let held = 500; held < 1_500; held += 33) {
        expect(press(true), "Enter stays claimed, so that it clicks no button").toBe(false);
        await wait(33);
      }
      expect(sent(END_TURN)).toBe(1);
      expect(sent({ type: "CancelAutoPass" })).toBe(0);
      expect(board().stack.map(({ id }) => id)).toEqual([WRATH]);

      press(false);
      await wait(0);
      expect(sent(END_TURN)).toBe(2);
    });
  });

  it("counts two lands tapped in quick succession, and the first of them again right after", async () => {
    const [first, second] = TAP_LANDS;
    await clickWhileAnotherPlays(() => dispatchAction(first));
    await wait(80);
    await expect(dispatchActionWithOutcome(second)).resolves.toEqual({ status: "applied" });
    await wait(80);
    await expect(dispatchActionWithOutcome(first)).resolves.toEqual({ status: "applied" });
    expect([sent(first), sent(second)]).toEqual([2, 1]);
  });

  it("loses no more than the clicks of one double click when the same thing is clicked on and on", async () => {
    await clickWhileAnotherPlays(() => dispatchAction(USE_CRYSTAL_BALL));
    for (let clicks = 1; clicks < 10; clicks += 1) {
      await wait(100);
      void dispatchAction(USE_CRYSTAL_BALL);
    }
    await wait(0);
    // At 0, 300 to 900 ms: a click after the first 300 ms ended nothing, so each of the later ones counts.
    expect(sent(USE_CRYSTAL_BALL)).toBe(8);
  });

  it("passes once while Space is held down", async () => {
    await startGame({ solo });
    render(<KeyboardHarness />);
    const passes = 40;
    for (let turn = 0; turn < passes; turn += 1) plays(4 + turn, lifeLoss(1));
    const press = (repeat: boolean) => window.dispatchEvent(new KeyboardEvent("keydown", { key: " ", code: "Space", repeat, cancelable: true }));
    press(false);
    await wait(500);
    for (let held = 500; held < 1_500; held += 33) {
      expect(press(true), "Space stays claimed, so that it clicks no button").toBe(false);
      await wait(33);
    }
    expect(sent(PASS)).toBe(1);

    press(false);
    await wait(0);
    expect(sent(PASS)).toBe(2);
  });

  it("plays the first of two fast clicks without its animations, and the second with them", async () => {
    await startGame({ solo });
    const heard = listen();
    plays(4, lifeLoss(1), turnedOver(1));
    plays(5, lifeLoss(2));
    const both = [dispatchActionWithOutcome(USE_CRYSTAL_BALL), dispatchActionWithOutcome(USE_CRYSTAL_BALL_AGAIN)];
    await wait(0);

    // The second is on its way already, on the first one's board.
    expect(board().turn_number).toBe(4);
    expect(useAnimationStore.getState().activeStep?.effects.map(({ event }) => event)).toEqual([lifeLoss(2)]);
    await wait(1_000);
    await expect(Promise.all(both)).resolves.toEqual([{ status: "applied" }, { status: "applied" }]);
    expect(board().turn_number).toBe(5);
    expect(heard).toEqual(["LifeChanged", "Transformed", "LifeChanged"]);
  });

  it("lets every sound still to come be heard, in order and once", async () => {
    await startGame({ solo });
    const heard = listen();
    plays(4, lifeLoss(1), turnedOver(1), { type: "TurnStarted", data: { player_id: HUMAN, turn_number: 4 } });
    void dispatchAction(USE_CRYSTAL_BALL);
    await wait(20);
    expect(heard).toEqual(["LifeChanged"]);

    void dispatchAction(USE_CRYSTAL_BALL_AGAIN);
    expect(heard).toEqual(["LifeChanged", "Transformed", "TurnStarted"]);
    await wait(10_000);
    expect(heard).toHaveLength(3);
  });

  it("is carried out on the board of an opponent's step that still plays", async () => {
    await startGame({ solo });
    plays(4, lifeLoss(1));
    const step = dispatchAiActionProposal({
      token: "opponent", semanticOwner: OPPONENT, actor: OPPONENT, action: { type: "PassPriority" },
    });
    await wait(20);
    expect(board().turn_number).toBe(3);

    plays(5);
    const click = dispatchActionWithOutcome(USE_CRYSTAL_BALL);
    await wait(0);

    await expect(step).resolves.toEqual({ status: "applied" });
    await expect(click).resolves.toEqual({ status: "applied" });
    expect(board().turn_number).toBe(5);
    expect(sent(USE_CRYSTAL_BALL)).toBe(1);
  });

  it.each([
    ["the hook of the dialogs", (action: GameAction) => renderHook(() => useGameDispatch()).result.current(action)],
    ["an engine-authored prompt", () => dispatchInteraction(
      { interactionId: "prompt", response: { type: "number", data: { value: 1 } } } as InteractionSubmission,
    )],
  ])("does the same when a dialog answers through %s", async (_what, answer) => {
    await startGame({ solo });
    plays(4, lifeLoss(1), turnedOver(1));
    const first = dispatchActionWithOutcome(USE_CRYSTAL_BALL);
    await wait(20);
    const shown: number[] = [];
    const stop = useGameStore.subscribe(({ gameState }, previous) => {
      if (gameState && gameState !== previous.gameState) shown.push(gameState.turn_number);
    });
    const reads = engine.adapter.getSnapshot.mock.calls.length;

    plays(5);
    const answered = answer(USE_CRYSTAL_BALL_AGAIN);
    await wait(0);
    stop();

    await answered;
    await expect(first).resolves.toEqual({ status: "applied" });
    expect(shown).toEqual([4, 5]);
    expect(isDispatchIdle()).toBe(true);
    // The two boards came with their answers: the engine did not have to be asked again.
    expect(engine.adapter.getSnapshot.mock.calls.length).toBe(reads);
    await wait(10_000);
    expect(board().turn_number).toBe(5);
  });

  it("sends two answers from dialogs in the order they were given", async () => {
    await startGame({ solo });
    // The answers wait in the one queue, where only what the new board offers is still sent.
    engine.offer(USE_CRYSTAL_BALL, USE_CRYSTAL_BALL_AGAIN, PLAY_FOREST);
    plays(4, lifeLoss(1));
    void dispatchAction(USE_CRYSTAL_BALL);
    await wait(20);

    const answers = [USE_CRYSTAL_BALL_AGAIN, PLAY_FOREST].map((action) => dispatchAction(action));
    await wait(0);
    await Promise.all(answers);
    expect(engine.mutateLocal.mock.calls.slice(-2).map(([{ command }]) => command.kind === "action" && command.action))
      .toEqual([USE_CRYSTAL_BALL_AGAIN, PLAY_FOREST]);
  });

  it.each([
    ["an automatic pass", () => dispatchAction(PASS, HUMAN, { automated: true })],
    ["a setting", () => dispatchAction(STOPS)],
    ["an opponent's step", () => dispatchAiActionProposal({
      token: "opponent", semanticOwner: OPPONENT, actor: OPPONENT, action: { type: "PassPriority" },
    })],
  ])("is not what %s is: the animations play on", async (_what, send) => {
    await startGame({ solo });
    plays(4, lifeLoss(1));
    void dispatchAction(USE_CRYSTAL_BALL);
    await wait(20);
    const playing = useAnimationStore.getState().activeStep;

    void send();
    await wait(0);

    expect(useAnimationStore.getState().activeStep).toBe(playing);
    expect(board().turn_number).toBe(3);
  });
});

describe("End turn while the call for the do-nothing opponents runs or is shown", () => {
  it("leaves the player's next turn alone when it is double-clicked, although the call has already reached it", async () => {
    await startGame({ withLoop: true });
    engine.recommendPassInTurn(3);
    engine.scriptNext((state) => ({ state: { ...state, lands_played_this_turn: 1 } }));
    // The player's pass, then the opponent's turn, up to the player's next main phase.
    engine.scriptNext((state) => ({
      state: {
        ...state, turn_number: 4, active_player: OPPONENT, priority_player: OPPONENT,
        waiting_for: waitingForFactory.priority(OPPONENT).build(),
      },
      events: [lifeLoss(1), turnedOver(1)],
    }));
    void dispatchAction(PLAY_FOREST);
    await wait(50);
    expect(engine.live()).toMatchObject({ turn_number: 5, active_player: HUMAN });
    expect(board()).toMatchObject({ turn_number: 3, active_player: HUMAN });
    expect(useAnimationStore.getState().activeStep).not.toBeNull();

    void dispatchPassTurn();
    await wait(120);
    expect(board().turn_number).toBe(5);
    void dispatchPassTurn();
    await wait(10_000);
    expect(sent(END_TURN)).toBe(0);
    expect(board()).toMatchObject({ turn_number: 5, active_player: HUMAN });

    void dispatchPassTurn();
    await wait(0);
    expect(sent(END_TURN)).toBe(1);
  });

  it("is carried out once when the call stops in the same turn, with the player to act", async () => {
    await startGame({ withLoop: true });
    engine.scriptNext((state) => ({
      state: { ...state, stack: [buildStackEntry({ id: FIRST_TRIGGER, source_id: CRYSTAL_BALL, controller: HUMAN })] },
    }));
    resolvesTokenNext(0);
    void dispatchAction(PLAY_FOREST);
    await wait(50);
    expect(engine.passiveSeats).toHaveBeenCalledOnce();
    expect([tokensOn(engine.live()), tokensOn(board())]).toEqual([1, 0]);
    expect(useAnimationStore.getState().activeStep).not.toBeNull();

    void dispatchPassTurn();
    await wait(0);
    expect(sent(END_TURN)).toBe(1);

    await wait(10_000);
    expect(sent(END_TURN)).toBe(1);
    expect(board()).toMatchObject({ turn_number: 5, active_player: HUMAN });
    expect(tokensOn(board())).toBe(1);
  });
});

describe("Undo pressed while an action still plays", () => {
  it("takes back that action and not the one before it, and nothing of it comes after", async () => {
    await startGame({ withLoop: true });
    await dispatchAction(PLAY_FOREST);
    plays(4, lifeLoss(1), turnedOver(1));
    const second = dispatchActionWithOutcome(USE_CRYSTAL_BALL);
    await wait(20);
    expect(useAnimationStore.getState().activeStep).not.toBeNull();

    await undoLastAction();

    await expect(second).resolves.toEqual({ status: "applied" });
    expect(useAnimationStore.getState().activeStep).toBeNull();
    expect(board().battlefield).toContain(FOREST_IN_HAND);
    await wait(10_000);
    expect(board()).toMatchObject({ turn_number: 3, active_player: HUMAN });
    expect(engine.live()).toEqual(board());

    // What the undone action had left to wait does not cut the next one short.
    plays(6, lifeLoss(1));
    void dispatchAction(USE_CRYSTAL_BALL);
    await wait(100);
    expect(useAnimationStore.getState().activeStep).not.toBeNull();
    await wait(1_000);
    expect(board().turn_number).toBe(6);
  });

  it("takes back a click that ended the animations, and not what it ended", async () => {
    await startGame();
    plays(4, lifeLoss(1));
    void dispatchAction(USE_CRYSTAL_BALL);
    await wait(20);
    plays(5, lifeLoss(1));
    void dispatchAction(USE_CRYSTAL_BALL_AGAIN);
    await wait(20);
    expect(board().turn_number).toBe(4);

    await undoLastAction();
    await wait(10_000);
    expect(board().turn_number).toBe(4);
    expect(engine.live()).toEqual(board());
  });
});

it("takes the same click again at once after an undo, on the board that came back", async () => {
  await startGame();
  plays(4, lifeLoss(1));
  void dispatchAction(USE_CRYSTAL_BALL_AGAIN);
  await wait(20);
  void dispatchAction(USE_CRYSTAL_BALL);
  await wait(50);
  await undoLastAction();

  await expect(dispatchActionWithOutcome(USE_CRYSTAL_BALL)).resolves.toEqual({ status: "applied" });
  expect(sent(USE_CRYSTAL_BALL)).toBe(2);
});

it("does not take a click in a new game for a repetition of one in the last", async () => {
  await startGame();
  plays(4, lifeLoss(1));
  void dispatchAction(USE_CRYSTAL_BALL_AGAIN);
  await wait(20);
  void dispatchAction(USE_CRYSTAL_BALL);
  await wait(20);

  await startGame();
  await expect(dispatchActionWithOutcome(USE_CRYSTAL_BALL)).resolves.toEqual({ status: "applied" });
});

describe("what one action sets off in solo practice", () => {
  it.each([
    ["", { overlay: false, reduced: false }],
    [" with the overlay on the page", { overlay: true, reduced: false }],
    [" with reduced motion", { overlay: true, reduced: true }],
  ])("a land with six Scute Swarms is over in half a second, with every token, sound and board in order%s", async (_how, { overlay, reduced }) => {
    if (reduced) vi.stubGlobal("matchMedia", () => Object.assign(new EventTarget(), { matches: true }));
    if (overlay) render(<AnimationOverlay containerRef={createRef<HTMLDivElement>()} />);
    await startGame({ withLoop: true });
    const heard = listen();
    const tokens: number[] = [];
    const shownAt: number[] = [];
    const stop = useGameStore.subscribe(({ gameState }, previous) => {
      if (!gameState || gameState === previous.gameState) return;
      tokens.push(tokensOn(gameState));
      shownAt.push(performance.now());
    });
    landfallNext();
    for (let index = 0; index < SWARMS; index += 1) resolvesTokenNext(index);

    void dispatchAction(PLAY_FOREST);
    const elapsed = await timeUntil(() => tokensOn(board()) === SWARMS);
    stop();

    expect(elapsed).toBeLessThanOrEqual(500);
    expect(tokens).toEqual([0, 1, 2, 3, 4, 5, 6]);
    // Still a chain to watch: the tokens come one after another, about as far apart each time.
    const gaps = shownAt.slice(1).map((at, index) => at - shownAt[index]);
    expect(Math.min(...gaps)).toBeGreaterThanOrEqual(50);
    expect(Math.max(...gaps)).toBeLessThanOrEqual(90);
    expect(heard.filter((kind) => kind === "TokenCreated")).toHaveLength(SWARMS);
    expect(heard[0]).toBe("LandPlayed");
  });

  it("a click in the middle of that chain gets in at once, and the rest still resolves", async () => {
    await startGame({ withLoop: true });
    landfallNext();
    resolvesTokenNext(0);
    void dispatchAction(PLAY_FOREST);
    await wait(20);
    expect(tokensOn(board())).toBe(0);
    expect(useAnimationStore.getState().activeStep).not.toBeNull();

    // The click comes before the next trigger, then the chain goes on.
    engine.scriptNext((state) => ({ state: { ...state, turn_number: 9 } }));
    for (let index = 1; index < SWARMS; index += 1) resolvesTokenNext(index);
    const boards: Array<[number, number]> = [];
    const stop = useGameStore.subscribe(({ gameState }, previous) => {
      if (gameState && gameState !== previous.gameState) boards.push([tokensOn(gameState), gameState.turn_number]);
    });
    const click = dispatchActionWithOutcome(USE_CRYSTAL_BALL);
    await wait(0);
    expect(boards.slice(0, 2)).toEqual([[1, 3], [1, 9]]);
    await expect(click).resolves.toEqual({ status: "applied" });

    const elapsed = await timeUntil(() => tokensOn(board()) === SWARMS);
    stop();
    expect(elapsed).toBeLessThanOrEqual(500);
    expect(boards.map(([tokens]) => tokens)).toEqual([1, 1, 2, 3, 4, 5, 6]);
    expect(sent(USE_CRYSTAL_BALL)).toBe(1);
    expect(sent(PLAY_FOREST)).toBe(1);
  });

  it("one action with forty different things to show is over in half a second, all of it heard", async () => {
    await startGame();
    const heard = listen();
    const events = Array.from({ length: 20 }, (_, index) => [lifeLoss(1), turnedOver(index)]).flat();
    plays(4, ...events);
    void dispatchAction(USE_CRYSTAL_BALL);

    expect(await timeUntil(() => board().turn_number === 4)).toBeLessThanOrEqual(500);
    expect(heard).toHaveLength(40);
  });

  it("each action has the half second to itself", async () => {
    await startGame();
    for (const turn of [4, 5, 6]) {
      plays(turn, lifeLoss(1));
      void dispatchAction(USE_CRYSTAL_BALL);
      expect(await timeUntil(() => board().turn_number === turn)).toBeGreaterThanOrEqual(295);
    }
  });

  it.each([
    ["the hook of the dialogs", (action: GameAction) => renderHook(() => useGameDispatch()).result.current(action)],
    ["an engine-authored prompt", () => dispatchInteraction(
      { interactionId: "prompt", response: { type: "number", data: { value: 1 } } } as InteractionSubmission,
    )],
  ])("so has a dialog's answer through %s, for the triggers that follow it", async (_what, answer) => {
    await startGame({ withLoop: true });
    plays(4, lifeLoss(1), lifeLoss(1), lifeLoss(1));
    void dispatchAction(USE_CRYSTAL_BALL);
    await timeUntil(() => board().turn_number === 4);

    landfallNext();
    for (let index = 0; index < SWARMS; index += 1) resolvesTokenNext(index);
    void answer(PLAY_FOREST);
    const elapsed = await timeUntil(() => tokensOn(board()) === SWARMS);
    expect(elapsed).toBeLessThanOrEqual(500);
    expect(elapsed).toBeGreaterThan(200);
  });

  it("passing the turn shows the opponent's turn, the draw and the banners within the half second", async () => {
    await startGame({ withLoop: true });
    const banners: string[] = [];
    vi.spyOn(useUiStore.getState(), "flashTurnBanner").mockImplementation((_text, turn, mine) => {
      banners.push(`${mine ? "mine" : "theirs"} ${turn}`);
    });
    const turnStarts = (player_id: number, turn_number: number): GameEvent => ({ type: "TurnStarted", data: { player_id, turn_number } });
    engine.scriptNext((state) => ({
      state: { ...state, turn_number: 4, active_player: OPPONENT, priority_player: OPPONENT, waiting_for: waitingForFactory.priority(OPPONENT).build() },
      events: [turnStarts(OPPONENT, 4)],
    }));
    engine.scriptNext((state) => ({
      state: { ...state, phase: "End", priority_player: HUMAN, waiting_for: waitingForFactory.priority(HUMAN).build() },
      events: [lifeLoss(1), turnedOver(1)],
    }));
    engine.scriptNext((state) => ({
      state: { ...state, turn_number: 5, active_player: HUMAN },
      events: [turnStarts(HUMAN, 5), lifeLoss(1), turnedOver(1)],
    }));

    void dispatchAction(PASS);
    const elapsed = await timeUntil(() => board().turn_number === 5);

    expect(elapsed).toBeLessThanOrEqual(500);
    expect(banners).toEqual([expect.stringContaining("theirs"), expect.stringContaining("mine")]);
  });

  it.each([
    ["the animation speed", { animationSpeedMultiplier: 0.5 }],
    ["one category", { pacingMultipliers: { ...defaultPacingMultipliers(), effects: 0.5 } }],
    ["everything a little", { animationSpeedMultiplier: 0.95, pacingMultipliers: { effects: 0.95, combat: 0.95, banners: 0.95 } }],
  ])("is no slower for a player who has made %s faster", async (_what, faster) => {
    await startGame({ withLoop: true });
    usePreferencesStore.setState(faster);
    landfallNext();
    for (let index = 0; index < SWARMS; index += 1) resolvesTokenNext(index);
    void dispatchAction(PLAY_FOREST);
    expect(await timeUntil(() => tokensOn(board()) === SWARMS)).toBeLessThanOrEqual(500);

    plays(4, ...Array.from({ length: 20 }, (_, index) => [lifeLoss(1), turnedOver(index)]).flat());
    void dispatchAction(USE_CRYSTAL_BALL);
    expect(await timeUntil(() => board().turn_number === 4)).toBeLessThanOrEqual(500);
  });

  it.each([
    ["the animation speed", { animationSpeedMultiplier: 1.5 }, 1_500],
    ["one category", { pacingMultipliers: { ...defaultPacingMultipliers(), effects: 2 } }, 2_000],
    ["one category, though the rest is faster", {
      animationSpeedMultiplier: 0.8, pacingMultipliers: { ...defaultPacingMultipliers(), effects: 2 },
    }, 1_600],
  ])("keeps the lengths of a player who has made %s slower", async (_what, own, lengthMs) => {
    await startGame();
    usePreferencesStore.setState(own);
    plays(4, ...[1, 2, 3, 4].flatMap((id) => [lifeLoss(1), turnedOver(id)]));
    void dispatchAction(USE_CRYSTAL_BALL);
    const elapsed = await timeUntil(() => board().turn_number === 4);
    expect(elapsed).toBeGreaterThan(lengthMs);
  });

  it("keeps the pace of every other game", async () => {
    await startGame({ solo: false, withLoop: true });
    landfallNext();
    for (let index = 0; index < SWARMS; index += 1) resolvesTokenNext(index);
    void dispatchAction(PLAY_FOREST);
    expect(await timeUntil(() => tokensOn(board()) === SWARMS)).toBeGreaterThan(3_000);
  });

  it("does not wait at all at Instant, as before", async () => {
    await startGame({ withLoop: true });
    usePreferencesStore.setState({ animationSpeedMultiplier: 0 });
    const heard = listen();
    landfallNext();
    for (let index = 0; index < SWARMS; index += 1) resolvesTokenNext(index);
    void dispatchAction(PLAY_FOREST);
    expect(await timeUntil(() => tokensOn(board()) === SWARMS)).toBeLessThanOrEqual(5);
    expect(heard.filter((kind) => kind === "TokenCreated")).toHaveLength(SWARMS);
  });
});
