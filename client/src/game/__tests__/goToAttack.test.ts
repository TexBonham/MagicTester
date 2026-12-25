/** One press on "Attack" leads from the main phase to the choice of attackers, on the path that a solo game takes. */
import { act } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { GameState, PhaseStop } from "../../adapter/types";
import { useAppNotificationStore } from "../../stores/appToastStore";
import { useGameStore } from "../../stores/gameStore";
import { useMultiplayerStore } from "../../stores/multiplayerStore";
import { usePreferencesStore } from "../../stores/preferencesStore";
import { gameObjectFactory } from "../../test/factories/gameObjectFactory";
import { buildStackEntry, gameStateFactory, waitingForFactory } from "../../test/factories/gameStateFactory";
import { goldfishEngine } from "../../test/helpers/goldfishEngine";
import { abandonPendingDispatches, dispatchAction, dispatchPassiveSeats, isDispatchIdle, undoLastAction } from "../dispatch";
import { goToAttack } from "../goToAttack";

vi.mock("../../services/gamePersistence", async (importOriginal) => ({
  ...await importOriginal<typeof import("../../services/gamePersistence")>(),
  loadCheckpoints: vi.fn().mockResolvedValue([]),
  saveOwnedLocalGame: vi.fn().mockResolvedValue(true),
}));
vi.mock("../debugLog", () => ({ debugLog: vi.fn() }));

const BEAR = 10;
const leadsTo = (data: "BeginCombat" | "DeclareAttackers") =>
  ({ pass_destination: { type: "Step", data }, combat_ready: { role: "Attack", creatures: [BEAR] } }) as GameState["derived"];
const MAIN = gameStateFactory.withPlayers(0, 1).withObjects(gameObjectFactory.creature(2, 2).withId(BEAR).build())
  .activePlayer(0).inPhase("PreCombatMain").priority(0).build({ derived: leadsTo("BeginCombat") });
const BEGIN: Partial<GameState> = { phase: "BeginCombat", derived: leadsTo("DeclareAttackers") };
const DECLARE: Partial<GameState> = {
  phase: "DeclareAttackers",
  waiting_for: waitingForFactory.declareAttackers({ player: 0, valid_attacker_ids: [BEAR], valid_attack_targets: [{ type: "Player", data: 1 }] }).build(),
};

let engine: ReturnType<typeof goldfishEngine>;
const store = () => useGameStore.getState();
const phase = () => store().gameState?.phase;
const passes = () => engine.mutateLocal.mock.calls.filter(([{ command }]) => command.kind === "action" && command.action.type === "PassPriority").length;
const priorityOf = (player: number) => ({ waiting_for: waitingForFactory.priority(player).build(), priority_player: player });
/** What the player's next passes lead to, one after the other, once the opponent has passed too. */
const answers = (...boards: Partial<GameState>[]) => {
  for (const board of boards) {
    engine.scriptNext((state) => ({ state: { ...state, ...priorityOf(1) } }));
    engine.scriptNext((state) => ({ state: { ...state, ...priorityOf(0), ...board } }));
  }
};
/** The do-nothing opponent, whose passes the app asks the engine for as in a real game: one step after the player's. */
let opponent = { plays: true };
let leaveTheTable: () => void;
function sitDown() {
  opponent = { plays: true };
  leaveTheTable = useGameStore.subscribe(({ waitingFor, pendingUndoId }, before) => {
    if (waitingFor === before.waitingFor || !opponent.plays || pendingUndoId !== null) return;
    if (waitingFor?.type === "Priority" && waitingFor.data.player === 1) setTimeout(() => void dispatchPassiveSeats([1]), 0);
  });
}
/** Wait for what the press leads to: it is over when nothing happens any more. */
async function pressAttack(): Promise<void> {
  void goToAttack();
  await atRest();
}
async function atRest(): Promise<void> {
  for (let quiet = 0; quiet < 3; quiet = isDispatchIdle() ? quiet + 1 : 0) await new Promise((done) => setTimeout(done, 5));
}

async function start(board: Partial<GameState> = {}): Promise<void> {
  engine = goldfishEngine({ ...MAIN, ...board });
  store().setGameMode("ai");
  useGameStore.setState({ soloPractice: true });
  await expect(store().initGame("attack", engine.adapter)).resolves.toBe("installed");
  sitDown();
}

beforeEach(() => {
  localStorage.clear();
  abandonPendingDispatches();
  store().reset();
  useMultiplayerStore.setState({ activePlayerId: 0, isSpectator: false });
  usePreferencesStore.setState({ animationSpeedMultiplier: 0, priorityPassingMode: "Standard", phaseStops: [] });
  useAppNotificationStore.setState({ notification: null });
});
afterEach(() => {
  leaveTheTable();
  abandonPendingDispatches();
  act(() => store().reset());
});

describe("one press on Attack", () => {
  it("goes on to the choice of attackers over a window with nothing in it, and Undo takes both steps back at once", async () => {
    await start();
    answers(BEGIN, DECLARE);

    await pressAttack();

    expect(phase()).toBe("DeclareAttackers");
    expect(passes()).toBe(2);
    expect(store().stateHistory).toHaveLength(1);
    await undoLastAction();
    expect(phase()).toBe("PreCombatMain");
    expect(passes()).toBe(2);
  });

  it("is over where the engine itself goes on to the choice", async () => {
    await start();
    answers(DECLARE);

    await pressAttack();

    expect(phase()).toBe("DeclareAttackers");
    expect(passes()).toBe(1);
  });

  it("stops where an opponent answers the pass", async () => {
    await start();
    answers({ stack: [buildStackEntry({ id: 90, source_id: 90, controller: 1 })] }, { ...BEGIN, stack: [] }, DECLARE);

    await pressAttack();
    expect(phase()).toBe("PreCombatMain");
    // The player lets it resolve: the beginning of combat then comes by another press.
    await dispatchAction({ type: "PassPriority" });
    await atRest();

    expect(phase()).toBe("BeginCombat");
    expect(passes()).toBe(2);
  });

  const stop = (scope: PhaseStop["scope"], phase: PhaseStop["phase"] = "BeginCombat") => ({ phase_stops: { 0: [{ phase, scope }] } });
  it.each<[string, Partial<GameState>]>([
    ["a trigger waits on the stack", { stack: [buildStackEntry({ id: 90, source_id: BEAR })] }],
    ["the player has a stop there on their turns", stop("OwnTurn")],
    ["the player has a stop there on every turn", stop("AllTurns")],
    ["the player holds every step open", { priority_passing_modes: { 0: "FullControl" } }],
    ["the pass no longer leads to an attack", { derived: { pass_destination: { type: "Step", data: "EndCombat" } } as GameState["derived"] }],
  ])("stops at the beginning of combat where %s", async (_why, change) => {
    await start();
    if (change.priority_passing_modes) usePreferencesStore.setState({ priorityPassingMode: "FullControl" });
    answers({ ...BEGIN, ...change }, DECLARE);

    await pressAttack();

    expect(phase()).toBe("BeginCombat");
    expect(passes()).toBe(1);
  });

  it("stops at the beginning of another player's combat", async () => {
    await start();
    engine.scriptNext((state) => ({ state: { ...state, ...BEGIN, active_player: 1 } }));

    await pressAttack();

    expect(phase()).toBe("BeginCombat");
    expect(passes()).toBe(1);
  });

  it.each([stop("OpponentsTurns"), stop("OwnTurn", "DeclareAttackers")])("isn't held up by a stop that is meant for something else", async (stops) => {
    await start(stops);
    answers(BEGIN, DECLARE);

    await pressAttack();

    expect(phase()).toBe("DeclareAttackers");
  });
});

describe("the beginning of combat that comes another way", () => {
  it("stays when Undo goes back to it", async () => {
    await start(BEGIN);
    answers(DECLARE);
    await dispatchAction({ type: "PassPriority" });
    await atRest();
    expect(phase()).toBe("DeclareAttackers");

    await undoLastAction();
    await atRest();

    expect(phase()).toBe("BeginCombat");
    expect(passes()).toBe(1);
  });

  it("stays when it is the answer to a pass of another kind", async () => {
    await start();
    answers(BEGIN, DECLARE);

    await dispatchAction({ type: "PassPriority" });
    await atRest();

    expect(phase()).toBe("BeginCombat");
    expect(passes()).toBe(1);
  });

  it.each([
    ["before the engine has answered", async () => {
      const answer = engine.keepBusy();
      return () => answer();
    }],
    ["while the opponent still has to pass", async () => {
      opponent.plays = false;
      return () => { opponent.plays = true; };
    }],
  ])("is never gone on from when Undo is pressed %s", async (_when, hold) => {
    await start(BEGIN);
    // A step to take back, and the main phase again.
    answers({ ...MAIN });
    await dispatchAction({ type: "PassPriority" });
    await atRest();
    expect(phase()).toBe("PreCombatMain");
    answers(BEGIN, DECLARE);

    const goOn = await hold();
    void goToAttack();
    await new Promise((done) => setTimeout(done, 10));
    const undone = undoLastAction();
    goOn();
    await undone;
    await atRest();
    if (phase() === "PreCombatMain") {
      await undoLastAction();
      await atRest();
    }

    expect(phase()).toBe("BeginCombat");
    expect(passes()).toBe(2);
  });
});

describe("when the engine fails", () => {
  const fails = () => engine.scriptNext(() => { throw new Error("no answer"); });

  it("leaves the player at the beginning of combat after the second pass, and says so", async () => {
    await start();
    answers(BEGIN);
    fails();

    await pressAttack();

    expect(phase()).toBe("BeginCombat");
    expect(useAppNotificationStore.getState().notification).not.toBeNull();
  });

  it("leaves the player in the main phase after the first", async () => {
    await start();
    fails();

    await pressAttack();

    expect(phase()).toBe("PreCombatMain");
    expect(passes()).toBe(1);
    expect(useAppNotificationStore.getState().notification).not.toBeNull();
  });
});
