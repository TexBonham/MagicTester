/** The decision box of the table view: what it asks at each moment, and what its buttons send. */
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { MemoryRouter } from "react-router";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { AttackTarget, CombatRequirement, GameObject, GameState, ObjectAction, Phase, StackEntryDisplay } from "../../../adapter/types";
import { dispatchAction, dispatchResolveAll, undoLastAction } from "../../../game/dispatch";
import { goToAttack } from "../../../game/goToAttack";
import { dispatchPassTurn } from "../../../game/passTurnRequest";
import { useGameStore, type GameStore } from "../../../stores/gameStore";
import { useMultiplayerStore } from "../../../stores/multiplayerStore";
import { useUiStore } from "../../../stores/uiStore";
import { buildEngineAdapterMock, mockLocalPosition } from "../../../test/factories/engineAdapterFactory";
import { gameObjectFactory } from "../../../test/factories/gameObjectFactory";
import { buildStackEntry, gameStateFactory } from "../../../test/factories/gameStateFactory";
import { envelopeAutoPass, passTurnEnvelopes } from "../../../test/factories/passTurnEnvelopes";
import { setGameStoreForTest } from "../../../test/helpers/gameStoreHelpers";
import { DecisionBox } from "../DecisionBox";
import { QuestionGuard } from "../QuestionGuard";

vi.mock("../../../game/dispatch", () => ({ dispatchAction: vi.fn(), dispatchResolveAll: vi.fn(), undoLastAction: vi.fn() }));
vi.mock("../../../game/goToAttack", () => ({ goToAttack: vi.fn() }));
vi.mock("../../../game/passTurnRequest", () => ({ dispatchPassTurn: vi.fn() }));

const creature = (id: number, name: string, power = 2, owner = 0) =>
  gameObjectFactory.creature(power, power).named(name).ownedBy(owner).withId(id).build();
const inHand = (id: number, name: string) => gameObjectFactory.instant().named(name).ownedBy(0).withId(id).inHand().build();
const HAND = [inHand(90, "Heroic Intervention"), inHand(91, "Beast Within"), inHand(92, "Opt"), inHand(93, "Cultivate")];
const MINE = [creature(10, "Omnath, Locus of Mana", 12), creature(11, "Craw Wurm", 6), creature(12, "Craw Wurm", 6), creature(13, "Craw Wurm", 6)];
const SWORDS = gameObjectFactory.instant().named("Swords to Plowshares").ownedBy(1).withId(40).build({ zone: "Stack" });

const TABLE = gameStateFactory
  .withPlayers({ id: 0, hand: HAND.map(({ id }) => id), turns_taken: 9 }, 1, 2, 3)
  .withObjects(...HAND, ...MINE, creature(20, "Wolf", 2, 1), SWORDS)
  .onTurn(33);
const TURN = (seat: number) => ({ owner: { type: "Individual", data: seat } }) as const;
const COMBAT = { type: "Step", data: "BeginCombat" } as const;
const READY = { role: "Attack", creatures: [10] } as const;

const offers = (...ids: number[]) =>
  Object.fromEntries(ids.map((id) => [id, [{ type: "CastSpell", data: { object_id: id } }] as unknown as ObjectAction[]]));

type Derived = NonNullable<GameState["derived"]>;

function show(gameState: GameState, { connectionLost = false, ...store }: Omit<Partial<GameStore>, "gameState"> & { connectionLost?: boolean } = {}) {
  setGameStoreForTest({
    gameState, gameMode: "ai", soloPractice: true, legalActions: [], legalActionsByObject: offers(90, 91),
    endContinuousEffectOffers: [], viewerInteraction: null, pendingUndoId: null, ...store,
  });
  return render(
    <MemoryRouter>
      <QuestionGuard>
        <DecisionBox prompts={null} menu={<button>Game menu</button>} connectionLost={connectionLost} />
      </QuestionGuard>
    </MemoryRouter>,
  );
}

/** Your own turn, or another player's, with priority and nothing on the stack. */
const turn = (phase: Phase, derived: Partial<Derived> = {}, active = 0) =>
  TABLE.activePlayer(active).inPhase(phase).priority(0)
    .build({ derived: { turn: TURN(active), pass_destination: COMBAT, combat_ready: READY, ...derived } } as never);

/** The same with a stack: its last entry resolves next. */
function stacked(details: Partial<StackEntryDisplay> & { controller: number }, { below = 0, kind = "Spell" as "Spell" | "Ability", seat = 1, id = 40 } = {}) {
  const entry = kind === "Spell"
    ? buildStackEntry({ id, source_id: 40, controller: details.controller })
    : buildStackEntry({
        id, source_id: 40, controller: details.controller,
        kind: { type: "TriggeredAbility", data: { source_id: 40, ability: { targets: [] }, description: "Draw a card." } } as never,
      });
  const state = TABLE.activePlayer(seat).inPhase("PreCombatMain").priority(0).build({
    derived: {
      turn: TURN(seat), pass_destination: { type: "Resolve" },
      stack_entry_details: { [id]: { source_name: "Swords to Plowshares", kind_label: kind, ...details } },
    },
  } as never);
  return {
    ...state,
    stack: [...Array.from({ length: below }, (_, index) => buildStackEntry({ id: 50 + index, source_id: 10, controller: 0 })), entry],
  } as GameState;
}

const PLAYERS = [1, 2, 3].map((data): AttackTarget => ({ type: "Player", data }));
function attack({ targets = PLAYERS, byAttacker, constraints }: {
  targets?: AttackTarget[]; byAttacker?: Record<string, AttackTarget[]>; constraints?: Record<string, CombatRequirement>;
} = {}, extra: GameObject[] = []) {
  const state = TABLE.activePlayer(0).inPhase("DeclareAttackers").declareAttackers({
    player: 0, valid_attacker_ids: MINE.map(({ id }) => id), valid_attack_targets: targets,
    valid_attack_targets_by_attacker: byAttacker, attacker_constraints: constraints,
  }).build({
    derived: {
      turn: TURN(0),
      unblocked_attack_previews: Object.fromEntries(MINE.map(({ id, power }) => [id, { damage: power!, life_loss_by_target: {} }])),
    },
  } as never);
  return { ...state, objects: { ...state.objects, ...Object.fromEntries(extra.map((object) => [object.id, object])) } } as GameState;
}

const undoable = (state: GameState): Pick<GameStore, "adapter" | "stateHistory" | "localPosition"> => ({
  adapter: buildEngineAdapterMock(state),
  stateHistory: [{ state, scope: mockLocalPosition(state).scope!, logSeq: 0 }],
  localPosition: mockLocalPosition(state),
});

const box = () => screen.getByRole("region", { name: "Your decision" });
const title = () => within(box()).getByRole("heading").textContent;
const button = (name: string | RegExp) => within(box()).getByRole("button", { name });
const names = () => within(box()).getAllByRole("button").map((element) => element.getAttribute("aria-label") ?? element.textContent);
const press = (name: string | RegExp) => fireEvent.click(button(name));
const sent = () => vi.mocked(dispatchAction).mock.calls.map(([action]) => action);
const ui = () => useUiStore.getState();

beforeEach(() => act(() => useMultiplayerStore.setState({ activePlayerId: 0, isSpectator: false, actionPending: false, playerNames: new Map() })));
afterEach(() => {
  vi.useRealTimers();
  cleanup();
  vi.clearAllMocks();
  act(() => {
    useGameStore.getState().reset();
    useGameStore.setState({ soloPractice: false, viewerInteraction: null });
    useUiStore.setState(useUiStore.getInitialState(), true);
  });
});

describe("your turn", () => {
  it("says how many cards can be played, and offers the attack and the end of the turn", () => {
    show(turn("PreCombatMain"));

    expect(title()).toBe("Your main phase");
    expect(box()).toHaveTextContent("You can play 2 cards. What you can use now has a yellow edge.");
    press("Attack");
    expect(goToAttack).toHaveBeenCalledOnce();
    press("End turn");
    expect(dispatchPassTurn).toHaveBeenCalledOnce();
    expect(sent()).toEqual([]);
  });

  it("offers the choice of attackers where the game has stopped at the beginning of combat", () => {
    show(turn("BeginCombat", { pass_destination: { type: "Step", data: "DeclareAttackers" } }));

    expect(names().slice(0, 2)).toEqual(["Choose attackers", "End turn"]);
    press("Choose attackers");
    expect(sent()).toEqual([{ type: "PassPriority" }]);
    expect(goToAttack).not.toHaveBeenCalled();
  });

  it("offers no attack without a creature that could attack: the button says where the pass leads", () => {
    show(turn("PreCombatMain", { combat_ready: { role: "Attack", creatures: [] } }));
    expect(button("Go to Combat")).toBeEnabled();
    expect(screen.queryByRole("button", { name: "Attack" })).toBeNull();
    cleanup();

    show(turn("PostCombatMain", { pass_destination: { type: "Step", data: "End" } }));
    expect(title()).toBe("Your main phase");
    expect(button("Go to End Step")).toBeEnabled();
  });

  it("says so when no card can be played, and counts one card as one", () => {
    show(turn("PreCombatMain"), { legalActionsByObject: {} });
    expect(box()).toHaveTextContent("No card can be played now.");
    cleanup();

    show(turn("PreCombatMain"), { legalActionsByObject: offers(90, 10) });
    expect(box()).toHaveTextContent("You can play 1 card.");
  });

  it("counts what can be played from elsewhere like the cards in hand", () => {
    const elsewhere = [
      gameObjectFactory.commander().named("Omnath, Locus of Mana").withId(95).build(),
      gameObjectFactory.instant().named("Think Twice").withId(96).inGraveyard().build(),
      gameObjectFactory.creature(4, 3).named("Bonecrusher Giant").withId(97).inExile().build(),
      { ...gameObjectFactory.artifact().named("Sol Ring").withId(98).inLibrary().build(), display_visible_to_viewer: true },
    ];
    const state = turn("PreCombatMain");
    const all: GameState = {
      ...state, command_zone: [95], exile: [97],
      objects: { ...state.objects, ...Object.fromEntries(elsewhere.map((card) => [card.id, card])) },
      players: state.players.map((player) => (player.id === 0 ? { ...player, graveyard: [96], library: [98] } : player)),
    };
    show(all, { legalActionsByObject: offers(95) });
    expect(box()).toHaveTextContent("You can play 1 card.");
    cleanup();

    show(all, { legalActionsByObject: offers(90, 95, 96, 97, 98) });
    expect(box()).toHaveTextContent("You can play 5 cards.");
  });

  it("names every other moment by turn and step, as the turn bar does", () => {
    show(turn("Upkeep"));
    expect(title()).toBe("Your turn 9: Upkeep");
    cleanup();

    show(turn("DeclareBlockers", { pass_destination: { type: "Unknown" } }, 2));
    expect(title()).toBe("Opponent 2's turn: Block");
    expect(button("Pass Priority")).toBeEnabled();
    // Another player's turn is not yours to end: there it passes until that turn is over.
    expect(button("Pass All")).toBeEnabled();
  });

  it("has one button, not two for the same thing, where the pass itself ends the turn", () => {
    show(turn("End", { pass_destination: { type: "NextTurn" } }));

    expect(names()).not.toContain("Go to Next Turn");
    press("End turn");
    expect(dispatchPassTurn).toHaveBeenCalledOnce();
    cleanup();

    // Where a Pass turn is refused, the pass is what is left.
    show(turn("End", { pass_destination: { type: "NextTurn" }, auto_pass_refusal: { type: "Unavailable" } as never }));
    expect(button("Go to Next Turn")).toBeEnabled();
  });

  it("offers what the engine offers beside the pass", () => {
    show(turn("PreCombatMain"), { legalActions: [{ type: "CompanionToHand" }] as never });
    press("Companion to Hand");
    expect(sent()).toEqual([{ type: "CompanionToHand" }]);
  });
});

describe("cards that lie revealed in a library", () => {
  const top = gameObjectFactory.land().named("Forest").withId(80).inLibrary().build();
  const theirs = gameObjectFactory.land().named("Swamp").ownedBy(3).withId(81).inLibrary().build();
  const revealed = (...ids: number[]): GameState => {
    const state = turn("PreCombatMain");
    return {
      ...state, objects: { ...state.objects, 80: top, 81: theirs }, revealed_cards: ids,
      players: state.players.map((player) => ({ ...player, library: player.id === 0 ? [80] : player.id === 3 ? [81] : [] })),
    };
  };

  it("are named in the box, and shown in the preview when pointed at", async () => {
    show(revealed(80, 81, 90));
    expect(box()).toHaveTextContent("Revealed: Forest, Swamp");
    fireEvent.pointerEnter(button("Swamp"), { pointerType: "mouse" });
    await vi.waitFor(() => expect(ui().inspectedObjectId).toBe(81));
  });

  it("are not spoken of when there are none", () => {
    show(revealed(90));
    expect(box()).not.toHaveTextContent("Revealed");
    expect(box()).not.toHaveTextContent("Top of your library");
  });

  it("include the player's own top card when only the player sees it, and no card below it", () => {
    const state = revealed();
    const seen = (id: number) => ({ ...state.objects[id], display_visible_to_viewer: true });
    const below = { ...gameObjectFactory.land().named("Island").withId(82).inLibrary().build(), display_visible_to_viewer: true };
    const mine = (objects: GameState["objects"], ...ids: number[]): GameState => ({
      ...state, revealed_cards: ids, objects: { ...state.objects, ...objects },
      players: state.players.map((player) => (player.id === 0 ? { ...player, library: [80, 82] } : player)),
    });
    show(mine({ 80: seen(80), 81: seen(81), 82: below }));
    expect(box()).toHaveTextContent("Top of your library: Forest");
    expect(box()).not.toHaveTextContent(/Island|Swamp|Revealed/);
    cleanup();

    // Everybody sees it: it is named once.
    show(mine({ 80: seen(80) }, 80));
    expect(box()).toHaveTextContent("Revealed: Forest");
    expect(box()).not.toHaveTextContent("Top of your library");
  });
});

describe("the stack", () => {
  const onOmnath = { controller: 1, targets: [{ target: { Object: 10 }, label: "Omnath, Locus of Mana" }] };

  it("says who casts what at what, names the answers, and offers Resolve and Undo", () => {
    const state = stacked(onOmnath);
    show(state, undoable(state));

    expect(title()).toBe("Opponent 1 casts Swords to Plowshares on Omnath");
    expect(box()).toHaveTextContent("You can answer with Heroic Intervention or Beast Within.");
    press("Resolve");
    expect(sent()).toEqual([{ type: "PassPriority" }]);
    // Once, not in the line of tools as well.
    press("Undo");
    expect(undoLastAction).toHaveBeenCalledOnce();
  });

  it("offers the end of the turn where there is nothing to undo", () => {
    show(stacked(onOmnath));
    expect(names().slice(0, 2)).toEqual(["Resolve", "Pass All"]);
  });

  it("counts the answers when they are many, and says when there are none", () => {
    show(stacked(onOmnath), { legalActionsByObject: offers(90, 91, 92, 93) });
    expect(box()).toHaveTextContent("You can answer with 4 cards.");
    cleanup();

    show(stacked(onOmnath), { legalActionsByObject: {} });
    expect(box()).toHaveTextContent("No card can answer it.");
  });

  it("names players and several targets", () => {
    show(stacked({ controller: 2, targets: [{ target: { Player: 0 }, label: "Player 1" }, { target: { Player: 3 }, label: "Player 4" }] }));
    expect(title()).toBe("Opponent 2 casts Swords to Plowshares on you and Opponent 3");
    cleanup();

    show(stacked({ controller: 0, targets: [{ target: { Player: 0 }, label: "Player 1" }] }));
    expect(title()).toBe("You cast Swords to Plowshares on yourself");
    cleanup();

    show(stacked({ controller: 1, targets: MINE.map(({ id, name }) => ({ target: { Object: id }, label: name })) }));
    expect(title()).toBe("Opponent 1 casts Swords to Plowshares on 4 targets");
  });

  it("speaks of your own spell and of abilities in their own words", () => {
    show(stacked({ controller: 0 }, { seat: 0 }));
    expect(title()).toBe("You cast Swords to Plowshares");
    expect(box()).toHaveTextContent("It takes effect when you click Resolve.");
    cleanup();

    // On another player's turn the same button only says that you pass.
    show(stacked({ controller: 0 }, { seat: 1 }));
    expect(button("Pass Priority")).toBeEnabled();
    expect(box()).toHaveTextContent("It takes effect when you click Pass Priority.");
    cleanup();

    show(stacked({ controller: 1 }, { kind: "Ability" }));
    expect(title()).toBe("Opponent 1's ability: Swords to Plowshares");
    expect(box()).toHaveTextContent("Draw a card.");
  });

  it("resolves everything at once only from two entries on", () => {
    show(stacked(onOmnath));
    expect(names()).not.toContain("Resolve all");
    cleanup();

    show(stacked(onOmnath, { below: 1 }));
    press("Resolve all");
    expect(dispatchResolveAll).toHaveBeenCalledExactlyOnceWith(0);
  });
});

describe("passing", () => {
  it("offers to stop, and nothing else", () => {
    const { plainOwnRequest } = passTurnEnvelopes;
    show(turn("Upkeep", {}, 1), { waitingFor: { type: "Priority", data: { player: 1 } }, viewerInteraction: { ...plainOwnRequest.viewerInteraction, canSubmit: false } });
    act(() => useGameStore.setState((s) => ({ gameState: { ...s.gameState!, auto_pass: envelopeAutoPass(plainOwnRequest) } })));

    expect(title()).toBe("Passing until the turn ends");
    press("Stop passing");
    expect(sent()).toEqual([{ type: "CancelAutoPass" }]);
  });

  it("offers to stop beside Resolve while the end of the turn waits for an answer", () => {
    const { heldOwnSeat } = passTurnEnvelopes;
    const state = stacked({ controller: 1 }, { seat: 0 });
    show({ ...state, auto_pass: envelopeAutoPass(heldOwnSeat) }, { viewerInteraction: heldOwnSeat.viewerInteraction });

    expect(names().slice(0, 2)).toEqual(["Resolve", "Stop passing"]);
  });

  it("has its two buttons, asleep, while another player acts", () => {
    show(turn("PreCombatMain", {}, 1), { waitingFor: { type: "Priority", data: { player: 1 } } });

    expect(title()).toBe("Opponent 1's turn: Main 1");
    expect(box()).toHaveTextContent("One moment…");
    expect(button("Waiting")).toBeDisabled();
    expect(button("Pass All")).toBeDisabled();
  });

  it("asks nothing any more once the game is over", () => {
    show(TABLE.gameOver(0).build());
    expect(title()).toBe("The game is over");
    expect(names()).not.toContain("Waiting");
  });

  it("asks nothing any more when the game ends while the turn was being passed", () => {
    const { plainOwnRequest } = passTurnEnvelopes;
    show({ ...TABLE.gameOver(0).build(), auto_pass: envelopeAutoPass(plainOwnRequest) }, {
      viewerInteraction: { ...plainOwnRequest.viewerInteraction, canSubmit: false },
    });
    expect(title()).toBe("The game is over");
    expect(names()).not.toContain("Stop passing");
  });
});

describe("an attack", () => {
  const seat = (data: number): AttackTarget => ({ type: "Player", data });

  it("starts with nobody chosen: no attack takes two presses", () => {
    show(attack());

    expect(title()).toBe("Choose your attackers");
    expect(button("Confirm attack")).toBeDisabled();
    press("No attack");
    expect(sent()).toEqual([]);
    press("Press again: no attack");
    expect(sent()).toEqual([{ type: "DeclareAttackers", data: { attacks: [] } }]);
  });

  it("adds up the engine's damage and sends each creature to its own target: parts of a pile at three opponents", () => {
    show(attack());
    act(() => {
      ui().aimAttackers([10], seat(1));
      ui().aimAttackers([11, 13], seat(2));
      ui().aimAttackers([12], seat(3));
    });

    expect(title()).toBe("4 attackers, 30 damage");
    expect(box()).toHaveTextContent("Click an opponent, then the creatures to send there. Click a pile's number to send only some of it.");
    press("Confirm attack");
    expect(sent()).toEqual([{
      type: "DeclareAttackers", data: { attacks: [[10, seat(1)], [11, seat(2)], [13, seat(2)], [12, seat(3)]] },
    }]);
  });

  it("gives the present aim to an attacker that came without a target, and shows it", () => {
    show(attack());
    act(() => {
      ui().setAttackAim(seat(3));
      ui().toggleAttacker(11);
    });

    expect(ui().attackTargetAssignments.get(11)).toEqual(seat(3));
    press("Confirm attack");
    expect(sent()).toEqual([{ type: "DeclareAttackers", data: { attacks: [[11, seat(3)]] } }]);
  });

  it("sends everything that stays back where the attack is aimed, and everything there when nothing stays back", () => {
    show(attack());
    act(() => ui().aimAttackers([10], seat(3)));
    press("Attack with everything");
    expect([...ui().attackTargetAssignments]).toEqual([[10, seat(3)], [11, seat(1)], [12, seat(1)], [13, seat(1)]]);

    act(() => ui().setAttackAim(seat(2)));
    press("Attack with everything");
    expect([...ui().attackTargetAssignments.values()]).toEqual([seat(2), seat(2), seat(2), seat(2)]);
  });

  it("says who is left without a target, and confirms nothing until each has one", () => {
    show(attack({ byAttacker: { 10: PLAYERS, 11: PLAYERS, 12: PLAYERS, 13: [seat(2)] } }));
    press("Attack with everything");

    expect(title()).toBe("4 attackers, 24 damage");
    expect(box()).toHaveTextContent("Without a target: Craw Wurm. Click an opponent they can attack.");
    expect(button("Confirm attack")).toBeDisabled();
    fireEvent.click(button("Confirm attack"));
    expect(sent()).toEqual([]);

    act(() => ui().setAttackAim(seat(2)));
    expect(ui().attackTargetAssignments.get(13)).toEqual(seat(2));
    expect(button("Confirm attack")).toBeEnabled();
    expect(box()).not.toHaveTextContent("Without a target");
  });

  it("leaves out who can attack nobody when everything attacks", () => {
    // The engine lists these too: "can't attack unless defending player controls an Island".
    show(attack({ byAttacker: { 10: PLAYERS, 11: PLAYERS, 12: [] } }));
    act(() => ui().toggleAttacker(12));
    expect(box()).toHaveTextContent("Can attack nobody: Craw Wurm. Click a creature to leave it out.");
    expect(box()).not.toHaveTextContent("Click an opponent they can attack");
    expect(button("Confirm attack")).toBeDisabled();

    press("Attack with everything");
    expect(title()).toBe("2 attackers, 18 damage");
    expect(box()).not.toHaveTextContent("Can attack nobody");
    press("Confirm attack");
    expect(sent()).toEqual([{ type: "DeclareAttackers", data: { attacks: [[10, seat(1)], [11, seat(1)]] } }]);
  });

  it("offers no attack with everything when nobody can attack anything", () => {
    show(attack({ targets: [], byAttacker: {} }));
    expect(button("Attack with everything")).toBeDisabled();
    expect(button("No attack")).toBeEnabled();
  });

  it("names the creatures that must attack until they do", () => {
    show(attack({ constraints: { 11: { kind: "MustAttack", defenders: [] } } }));
    expect(box()).toHaveTextContent("Must attack: Craw Wurm.");
    act(() => ui().aimAttackers([11], seat(1)));
    expect(box()).not.toHaveTextContent("Must attack");
  });

  it("offers what isn't a player as a button: an attack at a battle", () => {
    const battle: AttackTarget = { type: "Battle", data: 60 };
    show(attack({ targets: [...PLAYERS, battle] }, [gameObjectFactory.named("Invasion of Ikoria").ownedBy(0).withId(60).build({ card_types: { supertypes: [], core_types: ["Battle"], subtypes: ["Siege"] } })]));
    expect(button(/^Invasion of Ikoria/)).toHaveAttribute("aria-pressed", "false");
    expect(names().some((name) => /Opponent/.test(name ?? ""))).toBe(false);

    press(/^Invasion of Ikoria/);
    expect(button("Invasion of Ikoria, Attackers go here")).toHaveAttribute("aria-pressed", "true");
    act(() => ui().toggleAttacker(10));
    expect(button("Invasion of Ikoria, 12 damage coming")).toHaveAttribute("aria-pressed", "true");
    press("Confirm attack");
    expect(sent()).toEqual([{ type: "DeclareAttackers", data: { attacks: [[10, battle]] } }]);
  });
});

describe("blocks", () => {
  const blocking = TABLE.activePlayer(1).inPhase("DeclareBlockers").waitingFor({
    type: "DeclareBlockers",
    data: { player: 0, valid_blocker_ids: [10, 11], valid_block_targets: { 10: [20], 11: [20] }, block_draft_rooms: { 10: [1, 0], 11: [1, 0] } },
  }).build({ derived: { turn: TURN(1) } } as never);

  it("asks for a creature, then for the attacker, and sends the pairs", () => {
    show(blocking);
    expect(title()).toBe("Choose your blockers");
    expect(box()).toHaveTextContent("Click one of your creatures, then the attacker it blocks.");
    expect(button("Confirm blocks")).toBeDisabled();

    act(() => ui().combatClickHandler!(10));
    expect(box()).toHaveTextContent("Now click the attacker that Omnath, Locus of Mana blocks.");
    act(() => ui().combatClickHandler!(20));
    expect(title()).toBe("1 blocker");
    press("Confirm blocks");
    expect(sent()).toEqual([{ type: "DeclareBlockers", data: { assignments: [[10, 20]] } }]);
  });

  it("starts over with one press, and blocks nothing with two", () => {
    show(blocking);
    act(() => ui().combatClickHandler!(10));
    act(() => ui().combatClickHandler!(20));
    press("Start over");
    expect(title()).toBe("Choose your blockers");

    press("No block");
    press("Press again: no block");
    expect(sent()).toEqual([{ type: "DeclareBlockers", data: { assignments: [] } }]);
  });
});

describe("the line of tools", () => {
  it("has Undo, the passing mode, Solo and the menu", () => {
    const state = turn("PreCombatMain");
    show(state, undoable(state));
    expect(names().slice(2)).toEqual(["Undo", "Priority control: Normal", "Manual", "Solo", "Game menu"]);
    press("Undo");
    expect(undoLastAction).toHaveBeenCalledOnce();
  });

  it("shows the standing answers while there are any, to take them back", () => {
    show({
      ...turn("PreCombatMain"),
      priority_yields: [{ player: 0, target: { AllCopies: { card_id: 7 } } }] as never,
      may_trigger_auto_choices: [{ selector: { type: "ExactInstance", data: { source_id: 10 } }, choice: { type: "Accept" } }] as never,
    });
    expect(button(/Auto-passing.*1/)).toBeEnabled();
    expect(button(/Auto-deciding.*1/)).toBeEnabled();
    cleanup();

    show(turn("PreCombatMain"));
    expect(names().some((name) => /Auto-/.test(name ?? ""))).toBe(false);
  });

  it("stays in reach without a connection, unlike the decision", () => {
    const state = turn("PreCombatMain");
    show(state, { ...undoable(state), connectionLost: true });
    for (const name of ["Attack", "End turn", "Undo"]) expect(button(name).closest("[inert]"), name).not.toBeNull();
    for (const name of ["Solo", "Game menu"]) expect(button(name).closest("[inert]"), name).toBeNull();
  });
});

describe("a second press", () => {
  const click = (element: Element, detail: number) => {
    fireEvent.pointerDown(element);
    fireEvent.click(element, { detail });
  };

  const then = (gameState: GameState) => act(() => setGameStoreForTest({ gameState }));

  it("of a double click on Resolve doesn't resolve the opponents' next spell, whatever its name", () => {
    show(stacked({ controller: 1 }, { id: 41 }));
    click(button("Resolve"), 1);
    then(stacked({ controller: 1 }, { id: 40 }));
    click(button("Resolve"), 2);
    expect(sent()).toHaveLength(1);
    // A click of its own always counts.
    click(button("Resolve"), 1);
    expect(sent()).toEqual([{ type: "PassPriority" }, { type: "PassPriority" }]);

    then(turn("PreCombatMain"));
    click(button("Attack"), 2);
    expect(goToAttack).not.toHaveBeenCalled();
    click(button("Attack"), 1);
    expect(goToAttack).toHaveBeenCalledOnce();
  });

  it("goes on through your own triggers of one name as fast as you click, and stops at another", () => {
    const swarm = (id: number) => stacked({ controller: 0, source_name: "Scute Swarm" }, { id, kind: "Ability", seat: 0 });
    show(swarm(48));
    [47, 46, 45].forEach((next, index) => {
      click(button("Resolve"), index + 1);
      then(swarm(next));
    });
    expect(sent()).toHaveLength(3);

    then(stacked({ controller: 0, source_name: "Tireless Tracker" }, { id: 44, kind: "Ability", seat: 0 }));
    click(button("Resolve"), 4);
    expect(sent()).toHaveLength(3);
    click(button("Resolve"), 1);
    expect(sent()).toHaveLength(4);
  });

  it("of a double click with an empty stack goes no further than one step, and ends no second turn", () => {
    const step = (phase: Phase, extra: Partial<GameState> = {}) =>
      ({ ...turn(phase, { pass_destination: { type: "Step", data: "End" }, combat_ready: { role: "Attack", creatures: [] } }), ...extra });
    show(step("BeginCombat"));
    click(button("Go to End Step"), 1);
    then(step("PostCombatMain"));
    click(button("Go to End Step"), 2);
    expect(sent()).toHaveLength(1);
    click(button("Go to End Step"), 1);
    expect(sent()).toHaveLength(2);

    click(button("End turn"), 1);
    then(step("PostCombatMain", { turn_number: 37 }));
    click(button("End turn"), 2);
    expect(dispatchPassTurn).toHaveBeenCalledOnce();
    click(button("End turn"), 1);
    expect(dispatchPassTurn).toHaveBeenCalledTimes(2);
  });

  it("of a double click on End turn doesn't stop the passing that the first one began", () => {
    const { plainOwnRequest } = passTurnEnvelopes;
    show(turn("PreCombatMain"));
    click(button("End turn"), 1);
    act(() => useGameStore.setState({
      waitingFor: { type: "Priority", data: { player: 1 } }, viewerInteraction: { ...plainOwnRequest.viewerInteraction, canSubmit: false },
      gameState: { ...turn("PreCombatMain"), auto_pass: envelopeAutoPass(plainOwnRequest) },
    }));
    click(button("Stop passing"), 2);

    expect(dispatchPassTurn).toHaveBeenCalledOnce();
    expect(sent()).toEqual([]);
  });
});
