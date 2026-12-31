import { act, cleanup, render, renderHook } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { AttackTarget, GameState, WaitingFor } from "../../../adapter/types.ts";
import { dispatchAction, dispatchResolveAll } from "../../dispatch.ts";
import { dispatchPassTurn } from "../../passTurnRequest.ts";
import { useGameStore } from "../../../stores/gameStore.ts";
import { useMultiplayerStore } from "../../../stores/multiplayerStore.ts";
import { useUiStore } from "../../../stores/uiStore.ts";
import {
  buildGameState,
  buildPlayers,
  buildPriorityWaitingFor,
  buildStackEntry,
} from "../../../test/factories/gameStateFactory.ts";
import { envelopeAutoPass, passTurnEnvelopes } from "../../../test/factories/passTurnEnvelopes.ts";
import { setGameStoreForTest } from "../../../test/helpers/gameStoreHelpers.ts";
import { useActionDecision, type ActionDecision } from "../useActionDecision.ts";

vi.mock("../../dispatch.ts", () => ({ dispatchAction: vi.fn(async () => undefined), dispatchResolveAll: vi.fn() }));
vi.mock("../../passTurnRequest.ts", () => ({ dispatchPassTurn: vi.fn() }));

const ONE: AttackTarget = { type: "Player", data: 1 };
const TWO: AttackTarget = { type: "Player", data: 2 };

function attackPrompt(targets: AttackTarget[] = [ONE]): WaitingFor {
  return {
    type: "DeclareAttackers",
    data: {
      player: 0,
      valid_attacker_ids: [100, 101],
      valid_attack_targets: targets,
      valid_attack_targets_by_attacker: { "100": targets, "101": targets },
    },
  };
}

const BLOCK_PROMPT: WaitingFor = {
  type: "DeclareBlockers",
  data: {
    player: 0,
    valid_blocker_ids: [100],
    valid_block_targets: { "100": [200] },
    block_capacities: { "100": 1 },
    block_draft_rooms: { "100": [1] },
  },
};

const seat = (player: number) => buildPriorityWaitingFor({ data: { player } });
const spell = (controller: number) => buildStackEntry({ id: 40, source_id: 40, controller });
const toCombat = { pass_destination: { type: "Step", data: "BeginCombat" } } as const;

/** Seat 0's own first main phase in a game of three, unless told otherwise. */
function game(waitingFor: WaitingFor, extra: Partial<GameState> = {}) {
  setGameStoreForTest({
    gameState: buildGameState({
      players: buildPlayers([0, 1, 2]),
      active_player: 0,
      priority_player: 0,
      phase: "PreCombatMain",
      waiting_for: waitingFor,
      auto_pass: {},
      derived: toCombat,
      ...extra,
    }),
    gameMode: "ai",
    legalActions: [],
    endContinuousEffectOffers: [],
    viewerInteraction: null,
    pendingUndoId: null,
  });
}

function mount() {
  return renderHook(() => useActionDecision()).result;
}

/** The decision, which must be of the given kind. */
function as<Type extends ActionDecision["type"]>(
  result: { current: ActionDecision },
  type: Type,
): Extract<ActionDecision, { type: Type }> {
  expect(result.current.type).toBe(type);
  return result.current as Extract<ActionDecision, { type: Type }>;
}

const sent = () => vi.mocked(dispatchAction).mock.calls.map(([action]) => action);

beforeEach(() => {
  vi.mocked(dispatchAction).mockClear();
  vi.mocked(dispatchResolveAll).mockClear();
  vi.mocked(dispatchPassTurn).mockClear();
  act(() => {
    useMultiplayerStore.setState({ actionPending: false, isSpectator: false, playerNames: new Map() });
    useUiStore.setState({
      combatMode: null, selectedAttackers: [], pendingBlocker: null, blockerAssignments: new Map(),
      blockOffer: null, combatClickHandler: null,
    });
  });
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

describe("useActionDecision: attack", () => {
  it("offers no attack, in two presses, and an attack with everything", () => {
    vi.useFakeTimers();
    game(attackPrompt());
    const result = mount();

    let attack = as(result, "attack");
    expect(attack.attackers).toEqual([]);
    expect(attack.none).toMatchObject({ label: "Attack with None", stage: "ask", disabled: false });
    expect(attack.all).toMatchObject({ label: "Attack with All", disabled: false });
    expect(useUiStore.getState().combatMode).toBe("attackers");

    act(() => attack.none.press());
    attack = as(result, "attack");
    expect(sent()).toEqual([]);
    expect(attack.none).toMatchObject({ label: "Tap Again: Attack with None", stage: "confirm" });
    act(() => attack.none.press());
    expect(sent()).toEqual([{ type: "DeclareAttackers", data: { attacks: [] } }]);
    expect(as(result, "attack").none.stage).toBe("ask");
  });

  it("forgets the first press after a moment", () => {
    vi.useFakeTimers();
    game(attackPrompt());
    const result = mount();
    act(() => as(result, "attack").none.press());
    act(() => vi.advanceTimersByTime(1200));

    expect(as(result, "attack").none.stage).toBe("ask");
    act(() => as(result, "attack").none.press());
    expect(sent()).toEqual([]);
  });

  it("selects everything the engine lets attack, and clears it", () => {
    game(attackPrompt());
    const result = mount();
    act(() => as(result, "attack").all.press());

    expect(as(result, "attack").attackers).toEqual([100, 101]);
    expect(as(result, "attack").confirmLabel).toBe("Confirm Attackers (2)");
    expect(as(result, "attack").clear.label).toBe("Clear Attackers");
    act(() => as(result, "attack").clear.press());
    expect(as(result, "attack").attackers).toEqual([]);
    expect(useUiStore.getState().combatMode).toBe("attackers");
  });

  it("declares the attackers at the only target there is", () => {
    game(attackPrompt());
    const result = mount();
    act(() => as(result, "attack").all.press());
    act(() => as(result, "attack").confirm());

    expect(as(result, "attack").picker).toBeNull();
    expect(sent()).toEqual([{ type: "DeclareAttackers", data: { attacks: [[100, ONE], [101, ONE]] } }]);
  });

  it("asks for the targets where there is more than one, and declares the answer", () => {
    game(attackPrompt([ONE, TWO]));
    const result = mount();
    act(() => as(result, "attack").all.press());
    act(() => as(result, "attack").confirm());

    expect(sent()).toEqual([]);
    expect(as(result, "attack").picker).toMatchObject({
      requests: 1, validTargets: [ONE, TWO], validTargetsByAttacker: { "100": [ONE, TWO], "101": [ONE, TWO] },
    });
    // Asked again (its dialog can be moved aside), then taken back.
    act(() => as(result, "attack").confirm());
    expect(as(result, "attack").picker?.requests).toBe(2);
    act(() => as(result, "attack").picker?.cancel());
    expect(as(result, "attack").picker).toBeNull();

    act(() => as(result, "attack").confirm());
    act(() => as(result, "attack").picker?.confirm([[100, TWO], [101, ONE]]));
    expect(as(result, "attack").picker).toBeNull();
    expect(sent()).toEqual([{ type: "DeclareAttackers", data: { attacks: [[100, TWO], [101, ONE]] } }]);
  });

  it("closes the question about targets with the last attacker", () => {
    game(attackPrompt([ONE, TWO]));
    const result = mount();
    act(() => as(result, "attack").all.press());
    act(() => as(result, "attack").confirm());
    act(() => useUiStore.setState({ selectedAttackers: [] }));
    expect(as(result, "attack").picker).toBeNull();
    act(() => as(result, "attack").all.press());
    expect(as(result, "attack").picker).toBeNull();
  });

  it("drops a creature that the engine no longer lists, and keeps the others with their target", () => {
    game(attackPrompt([ONE, TWO]));
    const result = mount();
    act(() => as(result, "attack").all.press());
    expect(as(result, "attack").attackers).toEqual([100, 101]);

    // Its owner has conceded, say: the same prompt comes again without it.
    const again = attackPrompt([ONE, TWO]);
    if (again.type === "DeclareAttackers") again.data.valid_attacker_ids = [101];
    act(() => game(again));
    expect(as(result, "attack").attackers).toEqual([101]);
    act(() => as(result, "attack").confirm(new Map([[101, TWO]])));
    expect(sent()).toEqual([{ type: "DeclareAttackers", data: { attacks: [[101, TWO]] } }]);
  });

  it("declares given targets without asking, for the selected creatures only", () => {
    game(attackPrompt([ONE, TWO]));
    const result = mount();
    act(() => as(result, "attack").all.press());
    act(() => as(result, "attack").confirm(new Map([[101, ONE], [100, TWO], [999, ONE]])));

    expect(as(result, "attack").picker).toBeNull();
    expect(sent()).toEqual([{ type: "DeclareAttackers", data: { attacks: [[100, TWO], [101, ONE]] } }]);
  });

  it("sends no shortened attack when a selected creature has no target yet", () => {
    game(attackPrompt([ONE, TWO]));
    const result = mount();
    act(() => as(result, "attack").all.press());
    act(() => as(result, "attack").confirm(new Map([[100, TWO], [101, null]])));
    act(() => as(result, "attack").confirm(new Map([[100, TWO]])));

    expect(sent()).toEqual([]);
    expect(as(result, "attack").picker).toBeNull();
  });
});

describe("useActionDecision: block", () => {
  it("offers no block in two presses", () => {
    game(BLOCK_PROMPT, { active_player: 1 });
    const result = mount();
    expect(as(result, "block")).toMatchObject({
      blocks: [], pendingBlocker: null, none: { label: "Block with None", stage: "ask" },
    });
    expect(useUiStore.getState().combatMode).toBe("blockers");

    act(() => as(result, "block").none.press());
    expect(as(result, "block").none.label).toBe("Tap Again: Block with None");
    expect(sent()).toEqual([]);
    act(() => as(result, "block").none.press());
    expect(sent()).toEqual([{ type: "DeclareBlockers", data: { assignments: [] } }]);
  });

  it("stages clicked blocks, resets them and declares them", () => {
    game(BLOCK_PROMPT, { active_player: 1 });
    const result = mount();
    const click = (id: number) => act(() => useUiStore.getState().combatClickHandler?.(id));

    click(100);
    expect(as(result, "block").pendingBlocker).toBe(100);
    click(200);
    expect(as(result, "block").blocks).toEqual([[100, 200]]);
    expect(as(result, "block").confirm.label).toBe("Confirm Blockers (1)");

    act(() => as(result, "block").clear.press());
    expect(as(result, "block")).toMatchObject({ blocks: [], pendingBlocker: null, clear: { label: "Reset Blocks" } });

    click(100);
    click(200);
    act(() => as(result, "block").confirm.press());
    expect(sent()).toEqual([{ type: "DeclareBlockers", data: { assignments: [[100, 200]] } }]);
  });
});

describe("useActionDecision: priority", () => {
  it("names the step the pass leads to, and offers End turn", () => {
    game(seat(0));
    const priority = as(mount(), "priority");

    expect(priority).toMatchObject({
      window: "empty", resolveAll: null, passing: null, offers: [],
      pass: { label: "Go to Combat", disabled: false, leadsTo: { type: "Step", data: "BeginCombat" } },
      turn: { label: "End turn", disabled: false, action: "endTurn" },
    });
    priority.pass.press();
    expect(sent()).toEqual([{ type: "PassPriority" }]);
    priority.turn?.press();
    expect(dispatchPassTurn).toHaveBeenCalledOnce();
  });

  it("reads Go to Next Turn in the last step, and Pass Priority on another player's turn", () => {
    game(seat(0), { derived: { pass_destination: { type: "NextTurn" } } });
    expect(as(mount(), "priority").pass).toMatchObject({ label: "Go to Next Turn", leadsTo: { type: "NextTurn" } });
    cleanup();

    game(seat(0), {
      active_player: 1,
      derived: { ...toCombat, turn: { owner: { type: "Individual", data: 1 } } },
    });
    const theirs = as(mount(), "priority");
    expect(theirs.pass).toMatchObject({ label: "Pass Priority", leadsTo: { type: "Unknown" } });
    // Their turn is not this player's to end.
    expect(theirs.turn).toMatchObject({ label: "Pass All", action: "endTurn" });
  });

  it("offers Resolve and Resolve all while something is on the stack", () => {
    game(seat(0), { stack: [spell(1)], derived: { pass_destination: { type: "Resolve" } } });
    const priority = as(mount(), "priority");

    expect(priority).toMatchObject({
      window: "stack",
      pass: { label: "Resolve", leadsTo: { type: "Resolve" } },
      turn: { action: "endTurn" },
      resolveAll: { label: "Resolve all", disabled: false },
    });
    priority.pass.press();
    priority.resolveAll?.press();
    expect(sent()).toEqual([{ type: "PassPriority" }]);
    expect(dispatchResolveAll).toHaveBeenCalledWith(0);
  });

  it("refuses the pass the engine withholds, and every button while an answer is on its way", () => {
    game(seat(0), { stack: [spell(1)], derived: { pass_destination: null } });
    let priority = as(mount(), "priority");
    expect([priority.pass.disabled, priority.turn?.disabled, priority.resolveAll?.disabled]).toEqual([true, false, false]);
    cleanup();

    game(seat(0), { stack: [spell(1)] });
    act(() => useMultiplayerStore.setState({ actionPending: true }));
    priority = as(mount(), "priority");
    expect([priority.pass.disabled, priority.turn?.disabled, priority.resolveAll?.disabled]).toEqual([true, true, true]);
  });

  it("carries the engine's offers with their cost, and sends each as it came", () => {
    game(seat(0));
    const end = {
      type: "EndContinuousEffect",
      data: { group: 7, source_name: "Quicksilver Elemental", cost: { type: "Cost", shards: ["Blue"], generic: 1 } },
    } as const;
    act(() => useGameStore.setState({
      legalActions: [{ type: "CompanionToHand" }],
      endContinuousEffectOffers: [end as never],
    }));
    const { offers } = as(mount(), "priority");

    expect(offers).toMatchObject([
      { id: "companion", label: "Companion to Hand", cost: null, disabled: false },
      { id: "7", cost: end.data.cost, disabled: false },
    ]);
    expect(offers[1].label).toContain("Quicksilver Elemental");
    offers.forEach((offer) => offer.press());
    expect(sent()).toEqual([{ type: "CompanionToHand" }, end]);
  });
});

describe("useActionDecision: passing", () => {
  function envelope(env: (typeof passTurnEnvelopes)[keyof typeof passTurnEnvelopes], extra: Partial<GameState> = {}) {
    game(buildPriorityWaitingFor({ data: { player: env.viewer } }), {
      stack: [spell(1)], auto_pass: envelopeAutoPass(env), derived: { pass_destination: { type: "Resolve" } }, ...extra,
    });
    act(() => {
      useMultiplayerStore.setState({ activePlayerId: env.viewer });
      useGameStore.setState({ viewerInteraction: env.viewerInteraction, gameMode: "online" });
    });
  }

  it("says that the turn passes, and how to stop it", () => {
    game(seat(1), { active_player: 1, auto_pass: { 0: { type: "UntilTurnBoundary", until: "EndOfCurrentTurn" } } });
    const { request } = as(mount(), "passing");

    expect(request).toMatchObject({ type: "turn", label: "Passing…", stop: { label: "Stop passing", disabled: false } });
    if (request.type === "turn") request.stop?.press();
    expect(sent()).toEqual([{ type: "CancelAutoPass" }]);
  });

  it("shows a run through the stack with its stop", () => {
    game(seat(1), { stack: [spell(0)], auto_pass: { 0: { type: "UntilStackEmpty", initial_stack_len: 1} } });
    const { request } = as(mount(), "passing");

    expect(request).toMatchObject({ type: "run", stop: { label: "Resolving Stack..." } });
    request.stop?.press();
    expect(sent()).toEqual([{ type: "CancelAutoPass" }]);
  });

  it("answers a held request as an ordinary window whose Stop passing takes End turn's place", () => {
    envelope(passTurnEnvelopes.heldOwnSeat);
    const priority = as(mount(), "priority");

    expect(priority).toMatchObject({
      pass: { label: "Resolve" }, passing: null, resolveAll: { disabled: false },
      turn: { label: "Stop passing", action: "stopPassing" },
    });
    priority.turn?.press();
    expect(sent()).toEqual([{ type: "CancelAutoPass" }]);
  });

  it("keeps the player's paused run beside the pass it waits for", () => {
    game(seat(0), {
      stack: [spell(1)],
      auto_pass: { 0: { type: "UntilStackEmpty", initial_stack_len: 1} },
      derived: { pass_destination: { type: "Resolve" }, stack_run_pause: "FullControl" },
    });
    expect(as(mount(), "priority")).toMatchObject({
      pass: { label: "Resolve" }, resolveAll: null, passing: { type: "run", stop: { label: "Resolving Stack..." } },
    });
  });
});

describe("useActionDecision: not yours", () => {
  it("waits, with nothing to press", () => {
    game(seat(1), { active_player: 1 });
    expect(as(mount(), "waiting")).toMatchObject({
      label: "Waiting", turn: { label: "End turn", disabled: true }, resolveAll: null,
    });
    cleanup();
    game(seat(1), { active_player: 1, stack: [spell(1)] });
    expect(as(mount(), "waiting")).toMatchObject({ resolveAll: { label: "Resolve all", disabled: true } });
  });

  it("waits as well while a dialog asks for something else", () => {
    game({ type: "ChooseXValue", data: { player: 0 } } as unknown as WaitingFor);
    expect(mount().current.type).toBe("waiting");
  });
});

describe("useActionDecision: its effects run once", () => {
  it("leaves nothing behind when the attack is over or the view goes", () => {
    game(attackPrompt());
    const { result, unmount } = renderHook(() => useActionDecision());
    act(() => as(result, "attack").all.press());
    game(seat(0));
    expect(useUiStore.getState()).toMatchObject({ combatMode: null, selectedAttackers: [] });

    game(BLOCK_PROMPT, { active_player: 1 });
    expect(useUiStore.getState().combatClickHandler).not.toBeNull();
    unmount();
    expect(useUiStore.getState()).toMatchObject({ combatMode: null, combatClickHandler: null });
  });

  it("refuses a second owner, and accepts the next one after the first has gone", () => {
    game(attackPrompt());
    const Owner = () => {
      useActionDecision();
      return null;
    };
    const quiet = vi.spyOn(console, "error").mockImplementation(() => {});
    const first = render(<Owner key="classic" />);
    expect(() => render(<Owner />)).toThrow(/useActionDecision/);
    quiet.mockRestore();

    first.unmount();
    render(<Owner />).unmount();
  });

  it("keeps the attack when another view takes over in the same commit", () => {
    game(attackPrompt([ONE, TWO]));
    let decision: ActionDecision | undefined;
    const Owner = () => {
      decision = useActionDecision();
      return null;
    };
    const view = render(<Owner key="classic" />);
    act(() => useUiStore.setState({ selectedAttackers: [101] }));
    view.rerender(<Owner key="table" />);

    expect(decision).toMatchObject({ type: "attack", attackers: [101] });
    expect(useUiStore.getState().combatMode).toBe("attackers");
    view.unmount();
    expect(useUiStore.getState()).toMatchObject({ combatMode: null, selectedAttackers: [] });
  });

  it.each([
    ["nothing to declare", seat(1), null],
    ["the blocks", BLOCK_PROMPT, "blockers"],
  ] as const)("ends the attack that was over when another view took its place, before %s", (_next, waitingFor, combatMode) => {
    game(attackPrompt([ONE, TWO]));
    const Owner = () => {
      useActionDecision();
      return null;
    };
    const view = render(<Owner key="classic" />);
    act(() => useUiStore.setState({ selectedAttackers: [101] }));
    act(() => {
      game(waitingFor);
      view.rerender(<Owner key="table" />);
    });

    expect(useUiStore.getState()).toMatchObject({ combatMode, selectedAttackers: [] });
  });
});
