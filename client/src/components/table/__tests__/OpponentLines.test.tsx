import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { AttackTarget, GameObject, GameState, StackEntry } from "../../../adapter/types";
import { useGameStore, type GameStore } from "../../../stores/gameStore";
import { useMultiplayerStore } from "../../../stores/multiplayerStore";
import { useUiStore } from "../../../stores/uiStore";
import { gameObjectFactory } from "../../../test/factories/gameObjectFactory";
import {
  buildStackEntry, buildTargetSelectionProgress, gameStateFactory,
} from "../../../test/factories/gameStateFactory";
import { setGameStoreForTest } from "../../../test/helpers/gameStoreHelpers";
import { OpponentLines } from "../OpponentLines";

const basic = (name: string, id: number, owner: number) => gameObjectFactory.land().named(name).ownedBy(owner).withId(id)
  .build({ card_types: { supertypes: ["Basic"], core_types: ["Land"], subtypes: [name] } });
const plains = (id: number, owner: number) => basic("Plains", id, owner);
const BEAST = gameObjectFactory.creature(3, 3).named("Beast").ownedBy(1).withId(50).build();
const CARDS: GameObject[] = [
  ...[1, 2, 3].map((id) => plains(id, 1)),
  basic("Island", 4, 1),
  BEAST,
  gameObjectFactory.creature(1, 1).named("Scute Swarm").ownedBy(0).withId(60).build(),
  gameObjectFactory.creature(4, 4).named("Baloth").ownedBy(0).withId(61).build(),
];

const TABLE = gameStateFactory
  .withPlayers(
    { id: 0, life: 38 },
    { id: 1, life: 40, hand: [101, 102, 103, 104, 105, 106, 107], library: [201, 202], graveyard: [5] },
    { id: 2, life: 31, hand: [111] },
    { id: 3, life: 0, is_eliminated: true },
  )
  .withObjects(...CARDS, gameObjectFactory.instant().named("Opt").ownedBy(1).withId(5).inGraveyard().build())
  .priority(0);

const player = (id: number): AttackTarget => ({ type: "Player", data: id });

const onViewZone = vi.fn();
const onOpenPiles = vi.fn();
const dispatch = vi.fn<GameStore["dispatch"]>(async () => []);

function show(gameState: GameState) {
  setGameStoreForTest({ gameState, dispatch, gameMode: "ai", soloPractice: true });
  return render(<OpponentLines onViewZone={onViewZone} onOpenPiles={onOpenPiles} />);
}
const line = (number: number) => screen.getByRole("button", { name: new RegExp(`^Opponent ${number}, `) });
const permanentsOf = (number: number) => screen.queryByRole("group", { name: `Opponent ${number}: Permanents` });

beforeEach(() => act(() => useMultiplayerStore.setState({ activePlayerId: 0, isSpectator: false })));
afterEach(() => {
  cleanup();
  vi.clearAllMocks();
  act(() => {
    useGameStore.getState().reset();
    useUiStore.setState(useUiStore.getInitialState(), true);
    useMultiplayerStore.setState({ playerNames: new Map() });
  });
});

describe("what an opponent's line says", () => {
  it("names the opponent, life, cards in hand, the lands with their count, and how many others there are", () => {
    show(TABLE.build());

    expect(line(1)).toHaveAccessibleName("Opponent 1, 40 life, 7 cards, 4 lands: Plains ×3, Island + 1 other");
    expect(line(1)).toHaveTextContent("4 lands: Plains ×3, Island + 1 other");
    expect(line(2)).toHaveAccessibleName("Opponent 2, 31 life, 1 card, No lands");
  });

  it("shortens the names of the lands when there is no room, and never the number of the others", () => {
    show(TABLE.build());

    const others = within(line(1)).getByText("+ 1 other");
    expect(others).toHaveClass("flex-none");
    expect(others.closest(".truncate")).toBeNull();
    expect(within(line(1)).getByText("4 lands: Plains ×3, Island")).toHaveClass("truncate");
  });

  it("numbers the opponents, all of whom have the same commander", () => {
    act(() => useMultiplayerStore.setState({ playerNames: new Map([[1, "Kenrith"], [2, "Kenrith"], [3, "Kenrith"]]) }));
    show(TABLE.build());

    expect(screen.queryByText("Kenrith")).toBeNull();
    expect(screen.getAllByText(/^Opponent \d$/).map((name) => name.textContent)).toEqual(["Opponent 1", "Opponent 2", "Opponent 3"]);
  });

  it("carries the hooks that the page's other layers look for", () => {
    show(TABLE.build());

    const seat = document.querySelector("[data-player-hud='1']");
    expect(seat?.querySelector("[data-life-total='1']")).toHaveTextContent("40");
    expect(screen.getByTestId("player-area-1")).toBe(seat);
  });

  it("names the poison and the commander damage that can decide the game", () => {
    const game = TABLE.build({
      objects: { 60: { name: "Omnath, Locus of Mana" } },
      derived: { commander_damage_by_attacker: { 0: [{ commander: 60, victim: 1, damage: 12 }] } },
    });
    show({ ...game, players: game.players.map((seat) => (seat.id === 1 ? { ...seat, poison_counters: 3 } : seat)) });

    expect(line(1)).toHaveAccessibleName(expect.stringContaining("7 cards, 12 damage from Omnath, 3 poison counters, 4 lands"));
    expect(line(2)).toHaveAccessibleName(expect.not.stringContaining("poison"));
  });

  it("says that an opponent is out, and offers nothing there", () => {
    show(TABLE.build());

    const out = screen.getByRole("button", { name: "Opponent 3, Eliminated" });
    expect(out).toBeDisabled();
  });

  it("says what an opponent casts, for as long as its spell is the next to resolve", () => {
    const spell = (id: number, controller: number): StackEntry => buildStackEntry({ id, source_id: id, controller });
    const objects = {
      70: gameObjectFactory.instant().named("Swords to Plowshares").ownedBy(1).withId(70).build(),
      71: gameObjectFactory.instant().named("Heroic Intervention").ownedBy(0).withId(71).build(),
    };
    show(TABLE.withStack(spell(70, 1)).build({ objects }));
    expect(line(1)).toHaveAccessibleName(expect.stringMatching(/, Casts Swords to Plowshares$/));
    expect(line(2)).toHaveAccessibleName(expect.not.stringContaining("Casts"));

    const answered = TABLE.withStack(spell(70, 1), spell(71, 0)).build({ objects });
    setGameStoreForTest({ gameState: answered, dispatch });
    expect(line(1)).toHaveAccessibleName(expect.not.stringContaining("Casts"));
  });
});

describe("a click on an opponent's line", () => {
  it("opens the opponent's permanents, and closes them again", async () => {
    show(TABLE.build());
    expect(line(1)).toHaveAttribute("aria-expanded", "false");
    expect(permanentsOf(1)).toBeNull();

    await userEvent.click(line(1));
    expect(line(1)).toHaveAttribute("aria-expanded", "true");
    expect(within(permanentsOf(1)!).getByText("Beast")).toBeInTheDocument();
    expect(within(permanentsOf(1)!).getByText("×3")).toBeInTheDocument();
    expect(permanentsOf(2)).toBeNull();

    await userEvent.click(line(1));
    expect(permanentsOf(1)).toBeNull();
    expect(dispatch).not.toHaveBeenCalled();
  });

  it("chooses the opponent while the engine offers that", async () => {
    show(TABLE.targetSelection({
      player: 0, selection: buildTargetSelectionProgress({ current_legal_targets: [{ Player: 2 }] }),
    }).build());
    expect(line(2)).toHaveAccessibleName(expect.stringMatching(/, Can be chosen$/));
    expect(line(1)).toHaveAccessibleName(expect.not.stringContaining("Can be chosen"));

    await userEvent.click(line(2));

    expect(dispatch).toHaveBeenCalledExactlyOnceWith({ type: "ChooseTarget", data: { target: { Player: 2 } } });
    expect(permanentsOf(2)).toBeNull();
  });

  it("doesn't choose the opponent for the next target too when it is a double click", async () => {
    show(TABLE.targetSelection({
      player: 0, selection: buildTargetSelectionProgress({ current_legal_targets: [{ Player: 1 }, { Player: 2 }] }),
    }).build());

    await userEvent.dblClick(line(2));
    expect(dispatch).toHaveBeenCalledOnce();
  });
});

describe("during the player's attack", () => {
  const ATTACK = TABLE.declareAttackers({
    player: 0, valid_attacker_ids: [60, 61], valid_attack_targets: [player(1), player(2)],
  }).build({
    derived: { unblocked_attack_previews: {
      60: { damage: 1, life_loss_by_target: {} }, 61: { damage: 4, life_loss_by_target: {} },
    } },
  });
  const aimed = () => screen.getAllByRole("button", { pressed: true });

  it("aims at the first opponent until another line is clicked", async () => {
    show(ATTACK);
    expect(aimed()).toEqual([line(1)]);
    expect(line(1)).toHaveAccessibleName(expect.stringMatching(/, Attackers go here$/));

    await userEvent.click(line(2));

    expect(useUiStore.getState().attackAim).toEqual(player(2));
    expect(aimed()).toEqual([line(2)]);
    expect(line(1)).toHaveAccessibleName(expect.not.stringContaining("Attackers go here"));
    expect(permanentsOf(2)).toBeNull();
    expect(dispatch).not.toHaveBeenCalled();
  });

  it("adds up the engine's damage of the creatures that are sent to each opponent", () => {
    show(ATTACK);
    act(() => {
      useUiStore.getState().aimAttackers([60, 61], player(1));
    });
    expect(line(1)).toHaveAccessibleName(expect.stringMatching(/, Attackers go here, 5 damage coming$/));

    act(() => useUiStore.getState().aimAttackers([60], player(2)));

    expect(line(1)).toHaveAccessibleName(expect.stringContaining("4 damage coming"));
    expect(line(2)).toHaveAccessibleName(expect.stringContaining("1 damage coming"));
  });

  it("opens the permanents of an opponent who can't be attacked", async () => {
    show({ ...ATTACK, waiting_for: { ...ATTACK.waiting_for, data: {
      player: 0, valid_attacker_ids: [60], valid_attack_targets: [player(2)],
    } } } as GameState);

    await userEvent.click(line(1));

    expect(useUiStore.getState().attackAim).toBeNull();
    expect(permanentsOf(1)).not.toBeNull();
  });

  it("goes on saying who is attacked once the attack is declared", () => {
    show(TABLE.build({
      combat: { attackers: [
        { object_id: 60, defending_player: 2, attack_target: player(2) }, { object_id: 61, defending_player: 2, attack_target: player(2) },
      ] },
      derived: { attack_targets: { 60: player(2), 61: player(2) } },
    }));

    expect(line(2)).toHaveAccessibleName(expect.stringMatching(/, 2 attackers coming$/));
    expect(line(1)).toHaveAccessibleName(expect.not.stringContaining("coming"));
  });
});

describe("an opponent's open row", () => {
  const choosing = (...objects: number[]) => TABLE.targetSelection({
    player: 0, selection: buildTargetSelectionProgress({ current_legal_targets: objects.map((id) => ({ Object: id })) }),
  }).build();

  it("opens by itself while one of the permanents can be chosen, and closes after that", () => {
    show(choosing(50));
    expect(permanentsOf(1)).not.toBeNull();
    expect(permanentsOf(2)).toBeNull();

    setGameStoreForTest({ gameState: TABLE.build(), dispatch });

    expect(permanentsOf(1)).toBeNull();
  });

  it.each([[false, "shut"], [true, "open"]])("goes back to how the player had it (%s), whatever is clicked meanwhile", async (had) => {
    show(TABLE.build());
    if (had) await userEvent.click(line(1));
    setGameStoreForTest({ gameState: choosing(50), dispatch });

    expect(line(1)).toHaveAttribute("aria-disabled", "true");
    await userEvent.click(line(1));
    expect(permanentsOf(1)).not.toBeNull();
    setGameStoreForTest({ gameState: TABLE.build(), dispatch });

    expect(permanentsOf(1) !== null).toBe(had);
    expect(line(1)).not.toHaveAttribute("aria-disabled");
  });

  it("stays shut while only the player's own cards can be chosen", () => {
    show(choosing(60, 61));

    expect(permanentsOf(1)).toBeNull();
  });

  it("opens for a card in the opponent's graveyard, and marks that pile", () => {
    show(choosing(5));

    expect(within(permanentsOf(1)!).getByRole("button", { name: "Graveyard 1, Can be chosen" })).toBeInTheDocument();
  });

  it("opens the opponent's graveyard, exile and library in their windows", async () => {
    show(TABLE.build());
    await userEvent.click(line(1));
    const row = within(permanentsOf(1)!);

    await userEvent.click(row.getByRole("button", { name: "Library 2" }));
    await userEvent.click(row.getByRole("button", { name: "Graveyard 1" }));
    await userEvent.click(row.getByRole("button", { name: "Exile 0" }));

    expect(onViewZone.mock.calls.map(([zone, seat]) => [zone, seat])).toEqual([["library", 1], ["graveyard", 1], ["exile", 1]]);
    // Where the window gives the focus back to.
    expect(onViewZone.mock.calls[1][2]).toBe(row.getByRole("button", { name: "Graveyard 1" }));
  });

  const ALL_ZONES = 3 * 84 + 2 * 6;
  it("tells the view how wide the things in each open row are, so that it can make room", async () => {
    show(TABLE.build());
    expect(onOpenPiles).toHaveBeenLastCalledWith([]);

    await userEvent.click(line(1));
    // The Beast, the Plains and the Island, and the zones.
    expect(onOpenPiles).toHaveBeenLastCalledWith([[142, 100, 100, ALL_ZONES]]);

    await userEvent.click(line(2));
    expect(onOpenPiles).toHaveBeenLastCalledWith([[142, 100, 100, ALL_ZONES], [ALL_ZONES]]);
  });

  it("holds only what can be chosen when it opened by itself: no zone without such a card", async () => {
    const zones = () => within(permanentsOf(1)!).queryAllByRole("button", { name: /^(Library|Graveyard|Exile) / }).map((button) => button.textContent);
    show(choosing(50));
    expect(zones()).toEqual([]);
    expect(onOpenPiles).toHaveBeenLastCalledWith([[142, 100, 100]]);

    setGameStoreForTest({ gameState: choosing(50, 5), dispatch });
    expect(zones()).toEqual(["Graveyard 1"]);
    expect(onOpenPiles).toHaveBeenLastCalledWith([[142, 100, 100, 84]]);

    setGameStoreForTest({ gameState: TABLE.build(), dispatch });
    await userEvent.click(line(1));
    setGameStoreForTest({ gameState: choosing(50), dispatch });
    expect(zones()).toEqual(["Library 2", "Graveyard 1", "Exile 0"]);
  });

  it("says where to go for the opponents who are out of sight, and for whom something can be chosen there", () => {
    show(choosing(50));
    const area = screen.getByRole("region", { name: "Opponents" });
    for (const [name, value] of Object.entries({ clientHeight: 200, scrollHeight: 400, scrollTop: 50 })) {
      Object.defineProperty(area, name, { configurable: true, writable: true, value });
    }
    fireEvent.scroll(area);

    expect(screen.getByRole("button", { name: "Show Opponent 1, Can be chosen" })).toHaveTextContent("↑ Opponent 1 Can be chosen");
    expect(screen.getByRole("button", { name: "Show Opponent 3" })).toHaveTextContent("↓ Opponent 3");
  });
});
