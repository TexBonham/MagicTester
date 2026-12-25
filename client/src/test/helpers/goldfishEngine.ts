import { vi } from "vitest";

import {
  AdapterError,
  AdapterErrorCode,
  nextSnapshotSeq,
  persistedGameStateView,
  runLocalMutationInline,
  type AiProposalSubmission,
  type EngineAdapter,
  type GameAction,
  type GameEvent,
  type GameObject,
  type GameState,
  type LegalActionsResult,
  type LocalCaptureWire,
  type LocalCheckpoint,
  type LocalGamePosition,
  type LocalMutationCommand,
  type LocalMutationResult,
  type PersistedGameState,
  type SubmitResult,
} from "../../adapter/types";
import { buildEngineAdapterMock, mockLocalPosition } from "../factories/engineAdapterFactory";
import { gameObjectFactory } from "../factories/gameObjectFactory";
import { buildLegalActionsResult, buildStackEntry, gameStateFactory, waitingForFactory } from "../factories/gameStateFactory";

export const HUMAN = 0;
export const OPPONENT = 1;

export const FOREST_IN_HAND = 10;
export const BEARS = 11;
export const LANDS = [1, 2] as const;
export const CRYSTAL_BALL = 3;
export const LIBRARY = [20, 21, 22, 23];
const OPPONENT_LAND = 40;

type Rules = (state: GameState, action: GameAction, actor: number) => { state: GameState; events?: GameEvent[] };

function moved(state: GameState, id: number, changes: Partial<GameObject>): GameState["objects"] {
  return { ...state.objects, [id]: { ...state.objects[id], ...changes } };
}

function withHuman(state: GameState, changes: Partial<GameState["players"][number]>): GameState["players"] {
  return state.players.map((player) => (player.id === HUMAN ? { ...player, ...changes } : player));
}

/** A land tapped for mana, which can be taken back for as long as nothing has been paid with it, or untapped again. */
function turned(state: GameState, id: number, tapped: boolean): GameState {
  const others = (state.derived?.undoable_mana_taps ?? []).filter((other) => other !== id);
  return {
    ...state,
    objects: moved(state, id, { tapped }),
    derived: { ...state.derived, undoable_mana_taps: tapped ? [...others, id] : others } as GameState["derived"],
  };
}

function priorityTo(player: number): Pick<GameState, "waiting_for" | "priority_player"> {
  return { waiting_for: waitingForFactory.priority(player).build(), priority_player: player };
}

/** Turn 3, the human's first main phase: two untapped Forests, and a Forest and Grizzly Bears in hand. */
export function goldfishBoard(): GameState {
  const card = (id: number, name: string, zone: GameObject["zone"], visible = true) =>
    gameObjectFactory.withId(id).named(name).build({ zone, display_visible_to_viewer: visible });
  return gameStateFactory
    .withPlayers({ id: HUMAN, hand: [FOREST_IN_HAND, BEARS], library: [...LIBRARY] }, OPPONENT)
    .withObjects(
      ...LANDS.map((id) => card(id, "Forest", "Battlefield")),
      card(CRYSTAL_BALL, "Crystal Ball", "Battlefield"),
      card(FOREST_IN_HAND, "Forest", "Hand"),
      card(BEARS, "Grizzly Bears", "Hand"),
      ...LIBRARY.map((id) => card(id, "Hidden Card", "Library", false)),
      { ...card(OPPONENT_LAND, "Hidden Card", "Hand", false), owner: OPPONENT, controller: OPPONENT },
    )
    .onTurn(3)
    .activePlayer(HUMAN)
    .priority(HUMAN)
    .build();
}

/**
 * As much of the rules as the solo undo tests play through: a land, a two-mana creature, an activated
 * ability, and passes that resolve the stack or end the turn. The opponent plays a land and hands
 * priority back in its end step; the human draws for the turn, which ends their Auto-pass. "End turn"
 * passes all of that at once. Of the settings, only the priority mode is kept.
 */
const goldfishRules: Rules = (state, action, actor) => {
  const human = state.players[HUMAN];
  switch (action.type) {
    case "PlayLand": {
      const id = action.data.object_id;
      const next = {
        ...state,
        objects: moved(state, id, { zone: "Battlefield" }),
        battlefield: [...state.battlefield, id],
        players: withHuman(state, { hand: human.hand.filter((card) => card !== id) }),
      };
      return { state: actor === HUMAN ? next : { ...next, phase: "End", ...priorityTo(HUMAN) } };
    }
    case "CastSpell": {
      const id = action.data.object_id;
      const tapped = LANDS.reduce((objects, land) => ({ ...objects, [land]: { ...objects[land], tapped: true } }), state.objects);
      return {
        state: {
          ...state,
          objects: { ...tapped, [id]: { ...tapped[id], zone: "Stack" } },
          stack: [buildStackEntry({ id, source_id: id })],
          players: withHuman(state, { hand: human.hand.filter((card) => card !== id) }),
        },
      };
    }
    case "PassPriority": {
      // "Pay": what has been tapped is spent, and the player has priority again.
      if (state.waiting_for.type === "ManaPayment") {
        return { state: { ...state, derived: { ...state.derived, undoable_mana_taps: [] } as unknown as GameState["derived"], ...priorityTo(HUMAN) } };
      }
      if (state.stack.length > 0) {
        const id = state.stack[0].source_id;
        return {
          state: {
            ...state,
            objects: moved(state, id, { zone: "Battlefield" }),
            battlefield: [...state.battlefield, id],
            stack: [],
          },
        };
      }
      if (state.active_player === HUMAN) {
        return { state: { ...state, turn_number: state.turn_number + 1, active_player: OPPONENT, ...priorityTo(OPPONENT) } };
      }
      const [drawn, ...library] = human.library;
      return {
        events: [{ type: "ZoneChanged", data: { object_id: drawn, from: "Library", to: "Hand" } }],
        state: {
          ...state,
          turn_number: state.turn_number + 1,
          active_player: HUMAN,
          phase: "PreCombatMain",
          priority_passing_modes: {},
          objects: moved(state, drawn, { zone: "Hand", name: "Llanowar Elves", display_visible_to_viewer: true }),
          players: withHuman(state, { hand: [...human.hand, drawn], library }),
          ...priorityTo(HUMAN),
        },
      };
    }
    case "SetAutoPass": {
      // "End turn": passes until the turn is over, and so resolves what is on the stack first.
      const [pass, resolved] = [{ type: "PassPriority" } as const, state.stack.length > 0 ? goldfishRules(state, { type: "PassPriority" }, actor).state : state];
      return goldfishRules(resolved, pass, actor);
    }
    case "TapLandForMana":
      return { state: turned(state, action.data.selection.source.object_id, true) };
    case "UntapLandForMana":
      return { state: turned(state, action.data.object_id, false) };
    case "SetPriorityPassingMode":
      return { state: { ...state, priority_passing_modes: { ...state.priority_passing_modes, [actor]: action.data.mode } } };
    default:
      return { state };
  }
};

/** Installations so far: like the engine's, each new or restored game has its own. */
let installations = 0;

/**
 * A browser-local game as `WasmAdapter` serves one: one physical mutation at a time through the real
 * `runLocalMutationInline`, which takes the checkpoint before the action and drops it when the stack is
 * not empty. Only the rules are pretend.
 */
export function goldfishEngine(initial: GameState = goldfishBoard()) {
  let live = initial;
  let installation = "";
  const install = () => {
    installations += 1;
    installation = `goldfish-${installations}`;
  };
  install();
  let crashed = false;
  let revision = 0;
  let passRecommendedIn: (state: GameState) => boolean = () => false;
  let offered: GameAction[] = [];
  let offeredByCard: (state: GameState) => Record<string, GameAction[]> = () => ({});
  const scripted: Rules[] = [];

  /** A pass is recommended on Auto-pass, and wherever the player has nothing to decide: with a spell on the stack, or off their turn. */
  const legalResult = (state: GameState): LegalActionsResult => buildLegalActionsResult({
    actions: offered,
    legalActionsByObject: offeredByCard(state),
    autoPassRecommended: state.priority_player === HUMAN && (passRecommendedIn(state) || state.stack.length > 0
      || state.active_player !== HUMAN || state.priority_passing_modes?.[HUMAN] === "AutoPass"),
  });

  const position = (): LocalGamePosition => ({ ...mockLocalPosition(live, installation), position: `${installation}:${revision}` });
  /** Each board has a prompt object of its own, as the boards the real engine sends do. */
  const become = (state: GameState) => {
    live = { ...state, waiting_for: structuredClone(state.waiting_for) };
    revision += 1;
  };
  const capture = (): LocalCaptureWire => ({
    kind: "captured",
    context: position(),
    json: JSON.stringify({ state: live, precast_shortcut_runtime: null }),
  });
  const play = (action: GameAction, actor: number): { status: "applied"; result: SubmitResult } => {
    const { state, events = [] } = (scripted.shift() ?? goldfishRules)(live, action, actor);
    become(state);
    return { status: "applied", result: { events, log_entries: [] } };
  };

  const opponentsLand = { type: "PlayLand" as const, data: { object_id: OPPONENT_LAND, card_id: OPPONENT_LAND } };

  /**
   * `play_passive_seats` with these rules: the opponent's play, and the player's recommended passes,
   * until the stack changes, the player has to decide, or their own turn has come.
   */
  const playSeats = (
    { seats, playerPasses }: Extract<LocalMutationCommand, { kind: "seats" }>,
  ): AiProposalSubmission => {
    const beganOnTurn = live.turn_number;
    const played: SubmitResult[] = [];
    const nextAction = (): GameAction | null => {
      if (seats.includes(live.priority_player)) return opponentsLand;
      const ownTurnCame = live.active_player === HUMAN && live.turn_number !== beganOnTurn;
      return playerPasses === "whereRecommended" && !ownTurnCame && legalResult(live).autoPassRecommended
        ? { type: "PassPriority" } : null;
    };
    for (let action = nextAction(); action; action = nextAction()) {
      const { stack } = live;
      played.push(play(action, live.priority_player).result);
      if (live.stack.length !== stack.length) break;
    }
    return played.length === 0 ? { status: "stale", reason: "nothing_to_play" } : {
      status: "applied",
      result: { events: played.flatMap(({ events }) => events), log_entries: played.flatMap(({ log_entries }) => log_entries ?? []) },
    };
  };
  const passiveSeats = vi.fn(playSeats);

  /** What a request waits for before it reaches the engine: nothing, or the answer to the one before it. */
  let busy: Promise<void> = Promise.resolve();

  const mutateLocal = vi.fn<NonNullable<EngineAdapter["mutateLocal"]>>(async (request, admission) => {
    if (!admission.admit()) throw new Error("the game moved on before this action was sent");
    admission.posted();
    await busy;
    const run = () => runLocalMutationInline(request, {
      position,
      capture,
      snapshot: (localPosition) => ({ state: live, legalResult: legalResult(live), localPosition }),
      action: (actor, action) => play(action, actor),
      // The one interaction these games send is an answer, whatever it says.
      interaction: (actor) => play({ type: "ChooseOption", data: { choice: "answer" } }, actor),
      proposal: ({ action, actor }) => play(action, actor),
      contest: () => { throw new Error("a goldfish game has no contest"); },
      seats: passiveSeats,
    });
    let wire: ReturnType<typeof run>;
    try {
      wire = run();
    } catch (error) {
      admission.failed(true);
      throw error;
    }
    let receipt: LocalMutationResult;
    if (wire.kind === "notApplied") {
      receipt = wire;
    } else {
      const { checkpoint, pair } = wire;
      receipt = {
        ...wire,
        checkpoint: checkpoint?.kind === "captured" && checkpoint.context.scope
          ? { state: JSON.parse(checkpoint.json) as PersistedGameState, scope: checkpoint.context.scope }
          : undefined,
        pair: pair?.kind === "read"
          ? { kind: "read", snapshot: { ...pair.snapshot, state: live, seq: nextSnapshotSeq() } }
          : pair,
      };
    }
    admission.settled(receipt);
    return receipt;
  });

  const snapshot = async () => ({
    state: live, legalResult: legalResult(live), localPosition: position(), seq: nextSnapshotSeq(),
  });
  const adapter = buildEngineAdapterMock(initial, {
    mutateLocal,
    submitAction: vi.fn(async (action: GameAction, actor: number) => play(action, actor).result),
    getSnapshot: vi.fn(snapshot),
    captureLocalCheckpoint: vi.fn(async (expected?: string) => {
      const { context, json } = capture() as Extract<LocalCaptureWire, { kind: "captured" }>;
      if (expected !== undefined && expected !== context.position) return { kind: "stale" as const };
      return { kind: "captured" as const, context, state: JSON.parse(json) as PersistedGameState };
    }),
    // As the engine's rewind does, this keeps the live priority modes (`carry_priority_preferences_from`).
    undoToCheckpoint: vi.fn(async ({ state }: LocalCheckpoint) => {
      await busy;
      const restored = persistedGameStateView(JSON.parse(JSON.stringify(state)) as PersistedGameState);
      become({ ...restored, priority_passing_modes: live.priority_passing_modes });
      return { status: "restored" as const };
    }),
    // Without a saved game this only asks for the live one, which a crash has lost.
    resumeLocalGame: vi.fn(async (saved: PersistedGameState | null) => {
      if (!saved) return crashed ? { kind: "failed" as const } : { kind: "current" as const, snapshot: await snapshot() };
      crashed = false;
      install();
      become(persistedGameStateView(saved));
      return {
        kind: "installed" as const,
        result: {
          snapshot: await snapshot(),
          presentation: { outcome: "noop" as const, automatedResolutionCount: 0, omittedEventCount: 0, logEntries: [] },
          eligible: [],
          persistence: { kind: "skipped" as const },
        },
      };
    }),
    getAiActionProposal: vi.fn(async () => (live.priority_player === OPPONENT ? {
      token: `land-${revision}`,
      semanticOwner: OPPONENT,
      actor: OPPONENT,
      action: opponentsLand,
    } : null)),
  });

  return {
    adapter,
    mutateLocal,
    /** The engine's side of a call for the do-nothing opponents. */
    passiveSeats,
    /** The engine crashes: use it as its answer. The live game is lost until a saved one is put back. */
    crash: (): never => {
      crashed = true;
      throw new AdapterError(AdapterErrorCode.ENGINE_PANIC, "The engine crashed", true, "a panic message");
    },
    /** Change the engine's game, inside an answer that a test gives for it. */
    become: (change: (state: GameState) => GameState) => { become(change(live)); },
    /** The engine is at work until the returned function is called; what is sent meanwhile waits for it, in order. */
    keepBusy: () => {
      const { promise, resolve } = Promise.withResolvers<void>();
      busy = promise;
      return resolve;
    },
    /** The next action does this instead of what the rules say. */
    scriptNext: (rules: Rules) => { scripted.push(rules); },
    /** From the next board on, these are the player's legal actions. */
    offer: (...actions: GameAction[]) => { offered = actions; },
    /** From the next board on, this is what each card offers. Taps for mana stand only here, as in the engine's answer. */
    offerByCard: (offers: (state: GameState) => Record<string, GameAction[]>) => { offeredByCard = offers; },
    /** From the next board on, a pass is recommended at every decision, as after the player gives up their stops. */
    recommendPassEverywhere: () => { passRecommendedIn = () => true; },
    /** From the next board on, a pass is recommended throughout this turn, as when the player has nothing left to do in it. */
    recommendPassInTurn: (turn: number) => { passRecommendedIn = (state) => state.turn_number === turn; },
    /** The game the engine holds, whatever the store shows. */
    live: () => live,
  };
}
