import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { Profiler } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { AttackTarget, CombatRole, GameAction, GameObject, GameState, ObjectId } from "../../../adapter/types";
import type { ViewerInteraction } from "../../../adapter/generated/interaction";
import { dispatchAction } from "../../../game/dispatch";
import { useGameStore, type GameStore } from "../../../stores/gameStore";
import { useMultiplayerStore } from "../../../stores/multiplayerStore";
import { useUiStore } from "../../../stores/uiStore";
import { gameObjectFactory } from "../../../test/factories/gameObjectFactory";
import { buildStackEntry, buildTargetSelectionProgress, gameStateFactory } from "../../../test/factories/gameStateFactory";
import { seedBlockRooms, setGameStoreForTest } from "../../../test/helpers/gameStoreHelpers";
import { applyBlockClick } from "../../../game/choiceDraft";
import { TableBoard } from "../TableBoard";
import { YourRows } from "../YourRows";

vi.mock("../../../game/dispatch.ts", () => ({ dispatchAction: vi.fn(async () => undefined), isActionPending: () => false }));
vi.mock("../../../hooks/useCardImage.ts", () => ({ useCardImage: () => ({ src: null, isLoading: false }) }));

let next = 1;
const creature = (name: string, extra: Partial<GameObject> = {}) =>
  gameObjectFactory.creature(1, 1).named(name).withId(next++).build(extra);
const many = (count: number, make: () => GameObject) => Array.from({ length: count }, make);
const forest = (extra: Partial<GameObject> = {}) => gameObjectFactory.land().named("Forest").withId(next++).build(extra);
const clue = () => gameObjectFactory.artifact().named("Clue").withId(next++).build({ is_token: true });
const ids = (cards: readonly GameObject[]) => cards.map(({ id }) => id);
const seat = (id: number): AttackTarget => ({ type: "Player", data: id });
const tap = (object_id: ObjectId): GameAction => ({ type: "TapLandForMana", data: { selection: {
  source: { object_id, incarnation: 1 }, ability_index: null, mana_type: "Green", output: { type: "Concrete", data: "Green" },
  atomic_combination: null, restrictions: [], penalty: "None", taps_for_mana: [],
} } });
const ability = (source_id: ObjectId): GameAction => ({ type: "ActivateAbility", data: { source_id, ability_index: 0 } });

const PLAYERS = gameStateFactory.withPlayers(0, 1, 2, 3).activePlayer(0);
const readyTo = (role: CombatRole, creatures: readonly GameObject[]) => ({ combat_ready: { role, creatures: ids(creatures) } });

const onPiles = vi.fn();
const rows = <TableBoard><YourRows onPiles={onPiles} /></TableBoard>;
function show(gameState: GameState, store: Partial<Omit<GameStore, "gameState">> = {}) {
  setGameStoreForTest({ gameState, legalActionsByObject: {}, gameMode: "ai", soloPractice: true, ...store });
  return render(rows);
}

const row = (name: string) => screen.getByRole("group", { name });
/** The button of a card: its name starts with the card's. */
const tile = (name: string) => screen.getByRole("button", { name: new RegExp(`^${name}(,|$)`) });
const tiles = (name: string) => screen.queryAllByRole("button", { name: new RegExp(`^${name}(,|$)`) });
const labels = (name: string) => tiles(name).map((button) => button.getAttribute("aria-label"));
const number = (name: string) => screen.getByRole("button", { name: `How many of ${name}?` });
const field = (name: string) => screen.queryByRole("group", { name: `How many of ${name}?` });
const sent = () => vi.mocked(dispatchAction).mock.calls.map(([action]) => action);
const ui = () => useUiStore.getState();

beforeEach(() => act(() => useMultiplayerStore.setState({ activePlayerId: 0, isSpectator: false })));
afterEach(() => {
  cleanup();
  vi.clearAllMocks();
  act(() => {
    useGameStore.getState().reset();
    useGameStore.setState({ legalActionsByObject: {}, viewerInteraction: null });
    useUiStore.setState(useUiStore.getInitialState(), true);
  });
});

describe("the four rows", () => {
  const ready = many(3, () => creature("Beast")), waiting = [creature("Elf", { tapped: true }), creature("Wall")];
  const board = PLAYERS.withObjects(...ready, ...waiting, clue(), clue(), forest(), forest(), forest({ tapped: true })).priority(0);

  it("names each row, and counts its cards, not its piles", () => {
    show(board.build({ derived: readyTo("Attack", ready) }));

    expect(row("Can attack")).toHaveTextContent("3 creatures");
    expect(within(row("Can attack")).getAllByRole("button")).toHaveLength(1);
    expect(row("Just arrived or tapped")).toHaveTextContent("2 creatures");
    expect(row("Other permanents")).toHaveTextContent("2");
    expect(row("Lands")).toHaveTextContent("2 of 3 ready");
  });

  it("asks who can block once the player's attack is over", () => {
    show(board.build({ derived: readyTo("Block", [...ready, waiting[1]]) }));

    expect(row("Can block")).toHaveTextContent("4 creatures");
    expect(row("Tapped")).toHaveTextContent("1 creature");
  });

  it("has one row of creatures while the engine says nothing about fighting", () => {
    show(board.build());

    expect(row("Creatures")).toHaveTextContent("5 creatures");
    expect(screen.queryByText(/can (attack|block)/i)).toBeNull();
    expect(screen.getAllByRole("group")).toHaveLength(3);
  });

  it("makes one pile of equal cards whatever their pictures: a deck's basic lands get several of their own", () => {
    const printed = (collector_number: string) =>
      forest({ printed_ref: { oracle_id: "forest", face_name: "Forest" }, printing: { set_code: "m21", collector_number } });
    show(board.withObjects(printed("272"), printed("273"), printed("272"), printed("274")).build());

    expect(labels("Forest")).toEqual(["Forest, ×4, Ready"]);
  });

  it("tells the view how many piles each row holds", () => {
    show(board.build({ derived: readyTo("Attack", ready) }));
    expect(onPiles).toHaveBeenLastCalledWith([1, 2, 1, 2]);

    setGameStoreForTest({ gameState: board.build() });
    expect(onPiles).toHaveBeenLastCalledWith([3, 1, 2]);
  });
});

describe("what a card says", () => {
  it("gives the name, how many, every state and the numbers", () => {
    const omnath = creature("Omnath, Locus of Mana", { power: 12, toughness: 12, is_commander: true });
    const tracker = creature("Tireless Tracker", { power: 5, toughness: 4 });
    const freyalise = gameObjectFactory.planeswalker(5).named("Freyalise").withId(next++).build();
    const swarm = many(18, () => creature("Scute Swarm", { has_summoning_sickness: true, is_token: true }));
    show(PLAYERS.withObjects(omnath, tracker, freyalise, ...swarm).priority(0).build({
      derived: { ...readyTo("Attack", [omnath, tracker]), counter_display: { [tracker.id]: { pills: [{ counter: "P1P1", count: 2 }] } } },
    }));

    expect(labels("Omnath, Locus of Mana")).toEqual(["Omnath, Locus of Mana, Commander, 12/12"]);
    expect(labels("Tireless Tracker")).toEqual(["Tireless Tracker, 2 counters, 5/4"]);
    expect(labels("Freyalise")).toEqual(["Freyalise, Loyalty, 5"]);
    expect(labels("Scute Swarm token")).toEqual(["Scute Swarm token, ×18, Just arrived, 1/1"]);
    expect(tile("Scute Swarm token")).toHaveTextContent("Just arrived");
  });

  it("says on what an attached card is, and how many a card carries", () => {
    const omnath = creature("Omnath, Locus of Mana"), sword = gameObjectFactory.artifact().named("Sword").withId(next++)
      .build({ attached_to: { type: "Object", data: omnath.id } });
    const curse = gameObjectFactory.enchantment().named("Curse").withId(next++).build({ attached_to: { type: "Player", data: 2 } });
    show(PLAYERS.withObjects({ ...omnath, attachments: [sword.id] }, sword, curse).priority(0).build({ derived: readyTo("Attack", [omnath]) }));

    expect(labels("Omnath, Locus of Mana")).toEqual(["Omnath, Locus of Mana, 1 attached, 1/1"]);
    expect(tile("Sword")).toHaveTextContent("on Omnath");
    expect(labels("Curse")).toEqual(["Curse, on Opponent 2"]);
  });

  it("marks what is aimed at by the stack, apart from its equals", () => {
    const beasts = many(3, () => creature("Beast"));
    show(PLAYERS.withObjects(...beasts).withStack(buildStackEntry({ id: 90, source_id: 90, controller: 1 })).priority(0).build({
      derived: {
        ...readyTo("Block", beasts),
        stack_entry_details: { 90: { source_name: "Swords", kind_label: "Spell", targets: [{ target: { Object: beasts[1].id }, label: "Beast" }] } },
      } as never,
    }));

    expect(labels("Beast")).toEqual(["Beast, ×2, 1/1", "Beast, 1/1, Target"]);
  });
});

describe("a click", () => {
  it("uses the card, and only what can be used now says so", async () => {
    const clues = [clue(), clue()], henge = gameObjectFactory.artifact().named("Henge").withId(next++).build();
    show(PLAYERS.withObjects(...clues, henge).priority(0).build(), { legalActionsByObject: { [clues[1].id]: [ability(clues[1].id)] } });

    expect(tile("Clue token")).toHaveAccessibleName("Clue token, ×2, Ready, Can be used");
    expect(tile("Henge")).toHaveAccessibleName("Henge, Ready");
    await userEvent.click(tile("Clue token"));

    expect(sent()).toEqual([ability(clues[1].id)]);
  });

  it("taps a land for mana, which needs no mark of its own", async () => {
    const forests = many(3, forest).map((land) => ({ ...land, has_mana_ability: true }));
    show(PLAYERS.withObjects(...forests).priority(0).build(), {
      legalActionsByObject: Object.fromEntries(ids(forests).map((id) => [id, [tap(id)]])),
    });

    expect(tile("Forest")).toHaveAccessibleName("Forest, ×3, Ready");
    await userEvent.click(tile("Forest"));

    expect(sent()).toEqual([tap(forests[0].id)]);
  });

  it("takes back a tap whose mana is still there", async () => {
    const tapped = forest({ tapped: true });
    show(PLAYERS.withObjects(tapped).priority(0).build({ derived: { undoable_mana_taps: [tapped.id] } }));

    expect(tile("Forest")).toHaveAccessibleName("Forest, Tapped, Can be untapped again");
    await userEvent.click(tile("Forest"));

    expect(sent()).toEqual([{ type: "UntapLandForMana", data: { object_id: tapped.id } }]);
  });

  it("doesn't take the mana back with the second click of a double click", () => {
    const land = forest({ has_mana_ability: true });
    show(PLAYERS.withObjects(land).priority(0).build(), { legalActionsByObject: { [land.id]: [tap(land.id)] } });

    fireEvent.click(tile("Forest"), { detail: 1 });
    setGameStoreForTest({
      gameState: PLAYERS.withObjects({ ...land, tapped: true }).priority(0).build({ derived: { undoable_mana_taps: [land.id] } }),
      legalActionsByObject: {},
    });
    expect(tile("Forest")).toHaveAccessibleName("Forest, Tapped, Can be untapped again");
    fireEvent.click(tile("Forest"), { detail: 2 });

    expect(sent()).toEqual([tap(land.id)]);
  });

  it("only looks at a card without a use, also when something attached to it could be used", async () => {
    const bear = creature("Bear"), sword = gameObjectFactory.artifact().named("Sword").withId(next++)
      .build({ attached_to: { type: "Object", data: bear.id } });
    show(PLAYERS.withObjects({ ...bear, attachments: [sword.id] }, sword).priority(0).build(), {
      legalActionsByObject: { [sword.id]: [ability(sword.id)] },
      viewerInteraction: { attachmentViews: { [bear.id]: { hostId: bear.id, cards: [{ objectId: sword.id, submission: {} }] } } } as unknown as ViewerInteraction,
    });

    await userEvent.click(tile("Bear"));

    expect(ui()).toMatchObject({ selectedObjectId: bear.id, inspectedObjectId: bear.id, attachmentFanHostId: null });
    expect(sent()).toEqual([]);
  });

  it("does not let the second click of a double click fall on the card that has moved under the pointer", () => {
    const [clueToken, treasure] = [clue(), gameObjectFactory.artifact().named("Treasure").withId(next++).build()];
    show(PLAYERS.withObjects(clueToken, treasure).priority(0).build(), {
      legalActionsByObject: { [clueToken.id]: [ability(clueToken.id)], [treasure.id]: [ability(treasure.id)] },
    });

    fireEvent.click(tile("Clue token"), { detail: 1 });
    fireEvent.click(tile("Treasure"), { detail: 2 });
    expect(sent()).toEqual([ability(clueToken.id)]);

    fireEvent.click(tile("Treasure"), { detail: 1 });
    expect(sent()).toHaveLength(2);
  });
});

describe("emblems", () => {
  const emblem = (name: string, text: string, extra: Partial<GameObject> = {}) => gameObjectFactory.named("Emblem").build({
    zone: "Command", card_types: { supertypes: [], core_types: [], subtypes: [] }, is_emblem: true, emblem_source: { name }, static_definitions: [{ description: text }], ...extra,
  } as never);
  const FLIGHT = "Creatures you control get +2/+2 and have flying.";
  const game = (...emblems: GameObject[]) => {
    const ring = gameObjectFactory.artifact().named("Sol Ring").build();
    return PLAYERS.withObjects(ring, ...emblems).priority(0).build({ command_zone: ids(emblems) });
  };

  it("stand among the other permanents, equal ones as one pile, with what they do in their name", () => {
    show(game(
      emblem("Elspeth, Sun's Champion", FLIGHT), emblem("Nissa, Who Shakes the World", "Lands you control have indestructible."),
      emblem("Elspeth, Sun's Champion", FLIGHT), emblem("Elspeth, Sun's Champion", FLIGHT, { controller: 1 }),
    ));

    const row = within(screen.getByRole("group", { name: "Other permanents" }));
    expect(row.getAllByRole("button").map((button) => button.getAttribute("aria-label"))).toEqual([
      "Sol Ring, Ready",
      `Elspeth, Sun's Champion emblem, ×2, ${FLIGHT}`,
      "Nissa, Who Shakes the World emblem, Lands you control have indestructible.",
    ]);
    // They are no permanents, so they are counted apart.
    expect(row.getByText("1 + 3 emblems")).toBeInTheDocument();
  });

  it("are used with a click, through the one of the pile that the engine names", async () => {
    const momirs = many(2, () => emblem("Momir Vig, Simic Visionary", "{X}, Discard a card: Create a token."));
    show(game(...momirs), { legalActionsByObject: { [momirs[1].id]: [ability(momirs[1].id)] } });

    const tileOf = screen.getByRole("button", { name: /^Momir Vig/ });
    expect(tileOf).toHaveAccessibleName(expect.stringMatching(/Can be used$/));
    await userEvent.click(tileOf);

    expect(sent()).toEqual([ability(momirs[1].id)]);
  });
});

describe("a double click", () => {
  const quickly = (name: string, clicks = 2) => {
    for (let detail = 1; detail <= clicks; detail++) fireEvent.click(tile(name), { detail });
  };
  /** The game as it answers every click before the next one: the card that was used is gone, or tapped. */
  const answers = (left: () => GameObject[], store: () => Partial<Omit<GameStore, "gameState">>) => {
    const show = () => { setGameStoreForTest({ gameState: PLAYERS.withObjects(...left()).priority(0).build(), ...store() }); };
    vi.mocked(dispatchAction).mockImplementation(async () => show());
    return show;
  };
  afterEach(() => { vi.mocked(dispatchAction).mockImplementation(async () => undefined); });

  it("uses one card of a pile, also when the next one has taken its place", () => {
    const clues = [clue(), clue(), clue()];
    const left = () => clues.slice(sent().length);
    answers(left, () => ({ legalActionsByObject: Object.fromEntries(ids(left()).map((id) => [id, [ability(id)]])) }))();
    render(rows);

    quickly("Clue token", 3);
    expect(sent()).toEqual([ability(clues[0].id)]);

    quickly("Clue token", 1);
    expect(sent()).toEqual([ability(clues[0].id), ability(clues[1].id)]);
  });

  it("taps one land of a pile after the other, and doesn't untap the last", () => {
    const lands = many(3, () => forest({ has_mana_ability: true }));
    const state = () => lands.map((land, at) => ({ ...land, tapped: at < sent().length }));
    answers(state, () => ({ legalActionsByObject: Object.fromEntries(ids(lands.slice(sent().length)).map((id) => [id, [tap(id)]])) }))();
    render(rows);

    quickly("Forest", 1);
    fireEvent.click(tiles("Forest")[0], { detail: 2 });
    fireEvent.click(tiles("Forest")[0], { detail: 3 });
    fireEvent.click(tiles("Forest")[0], { detail: 4 });

    expect(sent()).toEqual(ids(lands).map(tap));
  });

  it("sends a pile into the attack and leaves it there", () => {
    const beasts = many(2, () => creature("Beast"));
    act(() => ui().setCombatMode("attackers"));
    show(PLAYERS.withObjects(...beasts).inPhase("DeclareAttackers").declareAttackers({
      player: 0, valid_attacker_ids: ids(beasts), valid_attack_targets: [seat(1)],
    }).build({ derived: readyTo("Attack", beasts) }));

    quickly("Beast");
    expect(ui().selectedAttackers).toEqual(ids(beasts));

    quickly("Beast", 1);
    expect(ui().selectedAttackers).toEqual([]);
  });

  it("takes one card of a pile for a choice of several", () => {
    const beasts = many(5, () => creature("Beast"));
    show(PLAYERS.withObjects(...beasts).effectZoneChoice({
      player: 0, cards: ids(beasts), count: 3, source_id: 1, effect_kind: "Sacrifice", zone: "Battlefield", destination: null,
    }).build());

    quickly("Beast");
    expect(ui().selectedCardIds).toHaveLength(1);
    quickly("Beast", 1);
    expect(ui().selectedCardIds).toHaveLength(2);
  });
});

describe("the player's attack", () => {
  const beasts = many(4, () => creature("Beast", { power: 4, toughness: 4 }));
  const swarm = many(18, () => creature("Scute Swarm"));
  const goaded = creature("Goaded Ogre");
  const attackers = [...beasts, ...swarm, goaded];
  const game = PLAYERS.withObjects(...attackers).inPhase("DeclareAttackers").declareAttackers({
    player: 0, valid_attacker_ids: ids(attackers), valid_attack_targets: [seat(1), seat(2), seat(3)],
    valid_attack_targets_by_attacker: {
      ...Object.fromEntries(ids([...beasts, ...swarm]).map((id) => [id, [seat(1), seat(2), seat(3)]])),
      [goaded.id]: [seat(1), seat(3)],
    },
  }).build({ derived: readyTo("Attack", attackers) });
  const attack = () => {
    act(() => ui().setCombatMode("attackers"));
    show(game);
  };
  const goingTo = (id: number) => ui().selectedAttackers.filter((attacker) => {
    const target = ui().attackTargetAssignments.get(attacker);
    return target?.type === "Player" && target.data === id;
  });

  it("sends a whole pile to the opponent aimed at, and takes it back", async () => {
    attack();
    act(() => ui().setAttackAim(seat(2)));

    await userEvent.click(tile("Beast"));
    expect(goingTo(2)).toEqual(ids(beasts));
    expect(labels("Beast")).toEqual(["Beast, ×4, 4/4, to Opponent 2"]);

    await userEvent.click(tile("Beast"));
    expect(ui().selectedAttackers).toEqual([]);
    expect(labels("Beast")).toEqual(["Beast, ×4, 4/4"]);
  });

  it("sends a pile that attacks elsewhere to the opponent aimed at now", async () => {
    attack();
    act(() => { ui().setAttackAim(seat(2)); ui().aimAttackers(ids(beasts), seat(1)); });

    await userEvent.click(tile("Beast"));

    expect(goingTo(1)).toEqual([]);
    expect(goingTo(2)).toEqual(ids(beasts));
  });

  it("says who can't attack the opponent aimed at, and does nothing with a click there", async () => {
    attack();
    expect(labels("Goaded Ogre")).toEqual(["Goaded Ogre, 1/1"]);

    act(() => ui().setAttackAim(seat(2)));
    expect(labels("Goaded Ogre")).toEqual(["Goaded Ogre, Can't attack Opponent 2, 1/1"]);
    expect(tile("Goaded Ogre")).toHaveTextContent("Not Opp. 2");
    await userEvent.click(tile("Goaded Ogre"));

    expect(ui().selectedAttackers).toEqual([]);
  });

  it.each([
    ["the opponent aimed at", { [goaded.id]: [seat(1), seat(3)] }, [seat(2)]],
    ["anybody", {}, [seat(1), seat(2)]],
    ["anybody, like all the others", {}, []],
  ])("takes out with a click who is picked but can't attack %s", async (_whom, byAttacker, targets) => {
    act(() => ui().setCombatMode("attackers"));
    show(PLAYERS.withObjects(goaded, ...beasts).inPhase("DeclareAttackers").declareAttackers({
      player: 0, valid_attacker_ids: ids([goaded, ...beasts]), valid_attack_targets: targets, valid_attack_targets_by_attacker: byAttacker,
    }).build({ derived: readyTo("Attack", [goaded, ...beasts]) }));
    // Picked on the classic board, where the targets are asked for later.
    act(() => { ui().toggleAttacker(goaded.id); beasts.forEach(({ id }) => ui().toggleAttacker(id)); });

    await userEvent.click(tile("Goaded Ogre"));
    expect(ui().selectedAttackers).toEqual(ids(beasts));
    await userEvent.click(tile("Beast"));
    expect(ui().selectedAttackers).toEqual([]);
  });

  it("asks how many of a pile, and sends that many", async () => {
    attack();
    act(() => ui().setAttackAim(seat(3)));

    await userEvent.click(number("Scute Swarm"));
    const input = within(field("Scute Swarm")!).getByRole("spinbutton");
    expect(input).toHaveFocus();
    await userEvent.type(input, "5");
    expect(goingTo(3)).toEqual(ids(swarm).slice(0, 5));
    // One tile for as long as the player counts, two afterwards.
    expect(tiles("Scute Swarm")).toHaveLength(1);

    await userEvent.click(screen.getByRole("button", { name: "One more" }));
    expect(goingTo(3)).toHaveLength(6);
    await userEvent.click(screen.getByRole("button", { name: "One fewer" }));
    await userEvent.click(screen.getByRole("button", { name: "One fewer" }));
    expect(goingTo(3)).toHaveLength(4);

    await userEvent.type(input, "{Enter}");
    expect(field("Scute Swarm")).toBeNull();
    expect(labels("Scute Swarm")).toEqual(["Scute Swarm, ×4, 1/1, to Opponent 3", "Scute Swarm, ×14, 1/1"]);
  });

  it("ends the question with Enter also after a click on + has left the focus nowhere", async () => {
    attack();
    const elsewhere = vi.fn();
    window.addEventListener("keydown", elsewhere);
    await userEvent.click(number("Beast"));
    await userEvent.click(screen.getByRole("button", { name: "One more" }));
    act(() => (document.activeElement as HTMLElement).blur());

    fireEvent.keyDown(document.body, { key: "Enter" });

    window.removeEventListener("keydown", elsewhere);
    expect(field("Beast")).toBeNull();
    expect(elsewhere).not.toHaveBeenCalled();
    expect(goingTo(1)).toHaveLength(1);
  });

  it("never sends more of a pile than it has", async () => {
    attack();
    await userEvent.click(number("Beast"));

    await userEvent.type(within(field("Beast")!).getByRole("spinbutton"), "99");

    expect(goingTo(1)).toEqual(ids(beasts));
    expect(within(field("Beast")!).getByRole("spinbutton")).toHaveValue("4");
    expect(screen.getByRole("button", { name: "One more" })).toBeDisabled();
  });

  it("closes the question with Escape, with a press elsewhere, and when the attack is over", async () => {
    attack();
    for (const close of [
      () => userEvent.keyboard("{Escape}"),
      () => userEvent.click(document.body),
      async () => setGameStoreForTest({ gameState: PLAYERS.withObjects(...attackers).priority(0).build() }),
    ]) {
      await userEvent.click(number("Beast"));
      expect(field("Beast")).not.toBeNull();
      await close();
      expect(field("Beast")).toBeNull();
    }
  });

  it("keeps apart what the engine has declared", () => {
    const [first, ...others] = beasts;
    show(PLAYERS.withObjects(...beasts).priority(0).build({
      combat: { attackers: [{ object_id: first.id, defending_player: 1, attack_target: seat(1) }] } as never,
      derived: { ...readyTo("Block", others), attack_targets: { [first.id]: seat(1) } },
    }));

    expect(within(row("Tapped")).getByRole("button")).toHaveAccessibleName("Beast, 4/4, to Opponent 1");
    expect(within(row("Can block")).getByRole("button")).toHaveAccessibleName("Beast, ×3, 4/4");
  });
});

describe("a choice among the cards", () => {
  const beasts = many(5, () => creature("Beast")), bear = creature("Bear");
  const sacrifice = (count: number, cards = ids([...beasts, bear])) => PLAYERS.withObjects(...beasts, bear).effectZoneChoice({
    player: 0, cards, count, source_id: 1, effect_kind: "Sacrifice", zone: "Battlefield", destination: null,
  }).build();

  it("takes one more of a pile with every click, and gives one back through the number", async () => {
    show(sacrifice(3));
    expect(tile("Beast")).toHaveAccessibleName("Beast, ×5, 1/1, Can be chosen");

    await userEvent.click(tile("Beast"));
    await userEvent.click(tile("Beast"));
    expect(ui().selectedCardIds).toHaveLength(2);
    expect(tile("Beast")).toHaveAccessibleName("Beast, ×5, 1/1, 2 chosen");

    await userEvent.click(number("Beast"));
    await userEvent.click(screen.getByRole("button", { name: "One fewer" }));
    expect(ui().selectedCardIds).toHaveLength(1);
    expect(sent()).toEqual([]);
  });

  it("takes no more than the choice asks for", async () => {
    show(sacrifice(2));
    await userEvent.click(tile("Bear"));
    for (let click = 0; click < 4; click++) await userEvent.click(tile("Beast"));

    expect(ui().selectedCardIds).toEqual([bear.id, beasts[0].id]);
  });

  it("gives a single card back with a second click", async () => {
    show(sacrifice(2));

    await userEvent.click(tile("Bear"));
    expect(tile("Bear")).toHaveAccessibleName("Bear, 1/1, Chosen");
    await userEvent.click(tile("Bear"));

    expect(ui().selectedCardIds).toEqual([]);
  });

  it("answers a choice of one at once, with a card of the pile that can be chosen", async () => {
    show(sacrifice(1, [beasts[2].id, beasts[4].id]));

    expect(tile("Bear")).toHaveAccessibleName("Bear, 1/1");
    expect(screen.queryByRole("button", { name: "How many of Beast?" })).toBeNull();
    await userEvent.click(tile("Beast"));

    expect(sent()).toEqual([{ type: "SelectCards", data: { cards: [beasts[2].id] } }]);
  });

  it("chooses a target", async () => {
    show(PLAYERS.withObjects(...beasts).targetSelection({
      player: 0, selection: buildTargetSelectionProgress({ current_legal_targets: [{ Object: beasts[3].id }] }),
    }).build());

    await userEvent.click(tile("Beast"));

    expect(sent()).toEqual([{ type: "ChooseTarget", data: { target: { Object: beasts[3].id } } }]);
  });
});

describe("the player's blocks", () => {
  it("picks a creature of a pile, and says what each of them does", async () => {
    const beasts = many(3, () => creature("Beast")), ogre = creature("Ogre", { controller: 1, owner: 1 });
    const mine = ids(beasts);
    show(PLAYERS.withObjects(...beasts, ogre).inPhase("DeclareBlockers").waitingFor({
      type: "DeclareBlockers",
      data: { player: 0, valid_blocker_ids: mine, valid_block_targets: Object.fromEntries(mine.map((id) => [id, [ogre.id]])) },
    }).build({ derived: readyTo("Block", beasts) }));
    const offer = seedBlockRooms(Object.fromEntries(mine.map((id) => [id, [1]])));
    act(() => { ui().setCombatMode("blockers"); ui().setCombatClickHandler((id) => applyBlockClick(offer, id)); });

    await userEvent.click(tile("Beast"));
    expect(ui().pendingBlocker).toBe(mine[0]);
    expect(labels("Beast")).toEqual(["Beast, 1/1, Click an attacker", "Beast, ×2, 1/1"]);

    act(() => applyBlockClick(offer, ogre.id));
    expect(labels("Beast")).toEqual(["Beast, 1/1, blocks Ogre", "Beast, ×2, 1/1"]);

    await userEvent.click(tiles("Beast")[1]);
    expect(ui().pendingBlocker).toBe(mine[1]);
  });
});

describe("drawing again", () => {
  it("leaves the rows alone while the pointer goes from card to card", () => {
    const board = [creature("Bear"), creature("Boar"), forest()];
    setGameStoreForTest({ gameState: PLAYERS.withObjects(...board).priority(0).build() });
    const drawn = vi.fn();
    render(<Profiler id="rows" onRender={drawn}>{rows}</Profiler>);
    drawn.mockClear();

    for (const name of ["Bear", "Boar", "Forest"]) {
      fireEvent.pointerEnter(tile(name).closest("[data-card-hover]")!, { pointerType: "mouse" });
    }

    expect(ui().inspectedObjectId).toBe(board[2].id);
    expect(drawn).not.toHaveBeenCalled();
  });
});
