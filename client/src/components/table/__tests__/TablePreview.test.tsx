import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { GameObject, GameState } from "../../../adapter/types";
import { useGameStore, type GameStore } from "../../../stores/gameStore";
import { useMultiplayerStore } from "../../../stores/multiplayerStore";
import { usePreferencesStore } from "../../../stores/preferencesStore";
import { useUiStore } from "../../../stores/uiStore";
import { buildKeywordViews } from "../../../test/factories/keywordViews";
import { gameObjectFactory } from "../../../test/factories/gameObjectFactory";
import { buildStackEntry, gameStateFactory } from "../../../test/factories/gameStateFactory";
import { setGameStoreForTest } from "../../../test/helpers/gameStoreHelpers";
import { TableBoard } from "../TableBoard";
import { TablePreview } from "../TablePreview";
import { YourLine } from "../YourLine";

const picture = vi.hoisted(() => ({ src: null as string | null }));
vi.mock("../../../hooks/useCardImage.ts", () => ({ useCardImage: () => ({ ...picture, isLoading: false }) }));
vi.mock("../../../hooks/useEngineCardData.ts", () => ({
  useEngineCardData: (name: string | null) => (name === "Tireless Tracker" ? { name, oracle_text: "Whenever a land enters, investigate." } : null),
  useLocalizedCardName: (name: string | null) => name,
  useCardParseDetails: () => null,
  useCardRulings: () => [],
}));

const OMNATH = gameObjectFactory.creature(12, 12).legendary().named("Omnath, Locus of Mana").withId(1).build({ is_commander: true });
const TRACKER = gameObjectFactory.creature(8, 7).named("Tireless Tracker").withId(2).build({
  base_power: 3, base_toughness: 2, attachments: [4], keywords: ["Trample"], base_keywords: [],
});
const SWORD = gameObjectFactory.artifact().named("Sword of Feast and Famine").withId(4).build({ attached_to: { type: "Object", data: 2 } });
const SWORDS = gameObjectFactory.instant().named("Swords to Plowshares").ownedBy(1).withId(5).build({ zone: "Stack" });
const HOOF = gameObjectFactory.creature(5, 5).named("Craterhoof Behemoth").inHand().withId(6).build();

const GAME = gameStateFactory.withPlayers({ id: 0, hand: [6] }, 1, 2, 3).withObjects(OMNATH, TRACKER, SWORD, HOOF).priority(0);
const plain = () => GAME.build({
  attribution: {
    2: { by_layer: {
      ModifyPT: [{ type: "Transient", data: { id: 7, mod_index: 0 } }, { type: "Transient", data: { id: 7, mod_index: 1 } }],
      Ability: [{ type: "Transient", data: { id: 7, mod_index: 2 } }],
    } },
  } as never,
  transient_continuous_effects: [{
    id: 7, source_id: 99, source_name: "Overrun",
    modifications: [{ type: "AddPower", value: 3 }, { type: "AddToughness", value: 3 }, { type: "AddKeyword", keyword: "Trample" }],
  }] as never,
  derived: {
    counter_display: { 2: { pills: [{ counter: "P1P1", count: 2 }, { counter: "stun", count: 1 }] } },
    ...buildKeywordViews({ 2: [{ keyword: "Trample", origin: { kind: "granted", source_name: "Overrun" } }] }),
  },
});
const stack = GAME.withObjects(SWORDS).withStack(buildStackEntry({ id: 5, source_id: 5, controller: 1 }));
const aimed = () => stack.build({
  derived: { stack_entry_details: { 5: {
    source_name: "Swords to Plowshares", kind_label: "Spell", controller: 1,
    targets: [{ target: { Object: 1 }, label: "Omnath, Locus of Mana" }, { target: { Player: 2 }, label: "Player 2" }, { target: { Player: 0 }, label: "Player 1" }],
  } } } as never,
});

function show(gameState: GameState, store: Partial<Omit<GameStore, "gameState">> = {}) {
  setGameStoreForTest({ gameState, legalActionsByObject: {}, gameMode: "ai", soloPractice: true, ...store });
  return render(<TableBoard><TablePreview density="full" /></TableBoard>);
}
const slot = () => screen.getByRole("region", { name: "Card you point at" });
const title = () => within(slot()).queryByRole("heading")?.textContent;
const point = (card: GameObject | null) => act(() => useUiStore.getState().inspectObject(card?.id ?? null));
const facts = () => within(slot()).getAllByRole("listitem").map((fact) => fact.textContent);
const large = () => document.querySelector("[data-card-preview]");

beforeEach(() => act(() => {
  useMultiplayerStore.setState({ activePlayerId: 0, isSpectator: false });
  // As `TableView` has it.
  usePreferencesStore.setState({ animationSpeedMultiplier: 0 });
}));
afterEach(() => {
  cleanup();
  vi.useRealTimers();
  picture.src = null;
  act(() => {
    useGameStore.getState().reset();
    useUiStore.setState(useUiStore.getInitialState(), true);
    usePreferencesStore.setState(usePreferencesStore.getInitialState(), true);
  });
});

describe("which card it shows", () => {
  it("shows the commander while there is nothing else", () => {
    show(plain());

    expect(title()).toBe("Omnath, Locus of Mana");
  });

  it("shows the top of the stack before the commander", () => {
    show(aimed());

    expect(title()).toBe("Swords to Plowshares");
  });

  it("shows the card pointed at before both, and a little longer than the pointer stays", () => {
    vi.useFakeTimers();
    show(aimed());

    point(TRACKER);
    expect(title()).toBe("Tireless Tracker");
    point(null);
    act(() => { vi.advanceTimersByTime(200); });
    expect(title()).toBe("Tireless Tracker");
    act(() => { vi.advanceTimersByTime(1000); });
    expect(title()).toBe("Swords to Plowshares");
  });

  it("says what it is for when there is no card at all", () => {
    show(gameStateFactory.withPlayers(0, 1).priority(0).build());

    expect(slot()).toHaveTextContent("Point at a card to see it here.");
  });

  it("forgets the card pointed at when another game takes this one's place", () => {
    show(plain());
    point(TRACKER);

    act(() => useGameStore.setState((s) => ({ gameSessionGeneration: s.gameSessionGeneration + 1 })));

    expect(useUiStore.getState().inspectedObjectId).toBeNull();
  });
});

describe("what it says beside the card", () => {
  it("gives a permanent's numbers, all of its state, and where its bonuses come from", () => {
    show(plain());
    point(TRACKER);

    expect(within(slot()).getByText("8/7")).toBeInTheDocument();
    expect(facts()).toEqual([
      "(base 3/2)", "2 +1/+1 counters", "1 stun counter", "Attached: Sword of Feast and Famine",
      "+3/+3 from Overrun", "Trample (from Overrun)",
    ]);
  });

  it("says who casts a spell, and at what it is aimed", () => {
    show(aimed());
    expect(facts()).toEqual(["Cast by Opponent 1", "aimed at Omnath, Locus of Mana, Opponent 2, you"]);

    point(OMNATH);
    expect(facts()).toEqual(["Commander", "Target"]);
  });

  it("says of an ability whose it is and what it does, beside the card that it comes from", () => {
    show(GAME.withStack({ ...buildStackEntry({ id: 60, source_id: 2, controller: 0 }), kind: { type: "TriggeredAbility", data: {} } } as never).build({
      derived: { stack_entry_details: { 60: {
        source_name: "Tireless Tracker", kind_label: "Triggered ability", controller: 0, ability_description: "Investigate.",
      } } } as never,
    }));

    expect(title()).toBe("Tireless Tracker");
    expect(facts()).toEqual(["Your ability", "Investigate."]);
  });

  it("says in full which opponent a creature can't attack", () => {
    const target = (data: number) => ({ type: "Player" as const, data });
    act(() => { useUiStore.getState().setCombatMode("attackers"); useUiStore.getState().setAttackAim(target(2)); });
    show(GAME.declareAttackers({
      player: 0, valid_attacker_ids: [OMNATH.id, TRACKER.id], valid_attack_targets: [target(1), target(2)],
      valid_attack_targets_by_attacker: { [OMNATH.id]: [target(1)], [TRACKER.id]: [target(1), target(2)] },
    }).build({ derived: { combat_ready: { role: "Attack", creatures: [OMNATH.id, TRACKER.id] } } }));

    point(OMNATH);
    expect(facts()).toEqual(["Can't attack Opponent 2", "Commander"]);
    point(TRACKER);
    expect(facts()).not.toContain("Can't attack Opponent 2");
    point(SWORD);
    expect(facts()).not.toContain("Can't attack Opponent 2");
  });

  it("says that a card in hand can't be played now", () => {
    show(plain());
    point(HOOF);
    expect(facts()).toEqual(["Can't be played now"]);

    act(() => useGameStore.setState({ legalActionsByObject: { 6: [{ type: "CastSpell", data: { object_id: 6, card_id: 6, targets: [] } }] } }));
    expect(within(slot()).queryAllByRole("listitem")).toEqual([]);
  });
});

describe("something of the game that is no card", () => {
  it("takes the place of the card while it is pointed at, with its explanation", async () => {
    const Line = () => <TableBoard><YourLine onViewZone={vi.fn()} /><TablePreview density="full" /></TableBoard>;
    setGameStoreForTest({ gameState: GAME.build({ monarch: 0 }), gameMode: "ai", soloPractice: true });
    render(<Line />);
    const monarch = screen.getByRole("button", { name: /^Monarch/ });

    fireEvent.pointerEnter(monarch);
    expect(title()).toBe("Monarch");
    expect(slot()).toHaveTextContent("draws an extra card at end of turn");
    fireEvent.pointerLeave(monarch);
    expect(title()).toBe("Omnath, Locus of Mana");

    act(() => monarch.focus());
    expect(title()).toBe("Monarch");
    point(TRACKER);
    expect(title()).toBe("Tireless Tracker");
    point(null);
    await waitFor(() => expect(title()).toBe("Monarch"));
    act(() => monarch.blur());
    await waitFor(() => expect(title()).toBe("Omnath, Locus of Mana"));
  });

  it("stays after a tap with a finger until the next press elsewhere", () => {
    setGameStoreForTest({ gameState: GAME.build({ monarch: 0 }), gameMode: "ai", soloPractice: true });
    render(<TableBoard><YourLine onViewZone={vi.fn()} /><TablePreview density="full" /></TableBoard>);
    const monarch = screen.getByRole("button", { name: /^Monarch/ });
    // A finger enters and leaves with every press, and the click comes after that.
    const tap = (element: Element) => {
      for (const press of [fireEvent.pointerEnter, fireEvent.pointerDown, fireEvent.pointerUp, fireEvent.pointerLeave]) press(element, { pointerType: "touch" });
      fireEvent.click(element);
    };

    tap(monarch);
    expect(title()).toBe("Monarch");
    fireEvent.pointerDown(monarch, { pointerType: "touch" });
    expect(title()).toBe("Monarch");

    fireEvent.pointerDown(document.body, { pointerType: "touch" });
    expect(title()).toBe("Omnath, Locus of Mana");
  });

  it("says what an emblem does, beside the card that it comes from", () => {
    const emblem = gameObjectFactory.named("Emblem").withId(40).build({
      zone: "Command", card_types: { supertypes: [], core_types: [], subtypes: [] }, is_emblem: true, emblem_source: { name: "Elspeth, Sun's Champion" },
      static_definitions: [{ description: "Creatures you control get +2/+2 and have flying." }],
    } as never);
    show(GAME.withObjects(emblem).build({ command_zone: [40] }));

    point(emblem);
    expect(title()).toBe("Elspeth, Sun's Champion emblem");
    expect(facts()).toEqual(["Emblem: Creatures you control get +2/+2 and have flying."]);
  });
});

describe("the card itself", () => {
  it("is the picture, or without one the card's text", () => {
    show(plain());
    point(TRACKER);
    expect(within(slot()).queryByRole("img")).toBeNull();
    expect(slot()).toHaveTextContent("Whenever a land enters, investigate.");
    cleanup();

    picture.src = "/tracker.jpg";
    show(plain());
    point(TRACKER);
    expect(within(slot()).getByRole("img", { name: "Tireless Tracker" })).toHaveAttribute("src", "/tracker.jpg");
  });

  it("is the hidden face of the player's own face-down card, and nothing at all of an opponent's", () => {
    const morph = (id: number, extra: Partial<GameObject>) => gameObjectFactory.creature(2, 2).named("").withId(id).build({
      face_down: true, face_down_cause: "Morph", ...extra,
      back_face: { name: "Tireless Tracker", card_types: TRACKER.card_types, keywords: [], abilities: [], color: [], power: 3, toughness: 2, mana_cost: TRACKER.mana_cost },
    });
    const mine = morph(30, { display_visible_to_viewer: true }), theirs = morph(31, { name: "Tireless Tracker", owner: 1, controller: 1 });
    show(gameStateFactory.withPlayers(0, 1).withObjects(mine, theirs).priority(0).build());

    point(mine);
    expect(title()).toBe("Tireless Tracker");
    expect(slot()).toHaveTextContent("Whenever a land enters, investigate.");
    point(theirs);
    expect(title()).toBe("Morph");
    expect(slot()).not.toHaveTextContent("Tireless Tracker");
    expect(slot()).not.toHaveTextContent("investigate");
  });

  it("is shown large while the pointer is on it", async () => {
    show(plain());
    expect(large()).toBeNull();

    fireEvent.pointerEnter(slot(), { pointerType: "mouse" });
    expect(large()).not.toBeNull();
    expect(useUiStore.getState().inspectedObjectId).toBe(OMNATH.id);

    fireEvent.pointerLeave(slot(), { pointerType: "mouse" });
    await waitFor(() => expect(large()).toBeNull());
  });

  it("is shown large with Alt, as on the classic board, but not without a card pointed at", () => {
    show(plain());
    act(() => useUiStore.getState().setAltHeld(true));
    expect(large()).toBeNull();
    act(() => useUiStore.getState().setAltHeld(false));

    point(TRACKER);
    act(() => useUiStore.getState().setAltHeld(true));

    expect(large()).not.toBeNull();
  });
});
