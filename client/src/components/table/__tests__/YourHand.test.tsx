import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { Profiler } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { GameAction, GameObject, GameState, ManaCost } from "../../../adapter/types";
import { dispatchAction } from "../../../game/dispatch";
import { useGameStore, type GameStore } from "../../../stores/gameStore";
import { useMultiplayerStore } from "../../../stores/multiplayerStore";
import { useUiStore } from "../../../stores/uiStore";
import { gameObjectFactory } from "../../../test/factories/gameObjectFactory";
import { buildStackEntry, gameStateFactory, targetSelectionWaitingForFactory } from "../../../test/factories/gameStateFactory";
import { setGameStoreForTest } from "../../../test/helpers/gameStoreHelpers";
import { YourHand } from "../YourHand";

vi.mock("../../../game/dispatch.ts", () => ({ dispatchAction: vi.fn(async () => undefined) }));
vi.mock("../../../hooks/useCardImage.ts", () => ({ useCardImage: () => ({ src: null, isLoading: false }) }));

const cost = (generic: number, ...shards: string[]): { mana_cost: ManaCost } => ({ mana_cost: { type: "Cost", shards, generic } });
const WAVE = gameObjectFactory.sorcery().named("Genesis Wave").inHand().withId(11).build(cost(0, "X", "Green", "Green", "Green"));
const HOOF = gameObjectFactory.creature(5, 5).named("Craterhoof Behemoth").inHand().withId(12).build(cost(5, "Green", "Green", "Green"));
const FOREST = gameObjectFactory.land().named("Forest").inHand().withId(13).build();
const OMNATH = gameObjectFactory.commander().named("Omnath, Locus of Mana").withId(20).build(cost(2, "Green"));
const FLAMES = gameObjectFactory.sorcery().named("Past in Flames").inGraveyard().withId(21).build(cost(3, "Red"));
const OPT = gameObjectFactory.instant().named("Opt").inGraveyard().withId(22).build(cost(0, "Blue"));
const GIANT = gameObjectFactory.creature(4, 3).named("Bonecrusher Giant").inExile().withId(23).build(cost(2, "Red"));

const cast = ({ id, card_id }: GameObject): GameAction => ({ type: "CastSpell", data: { object_id: id, card_id, targets: [] } });
const land = ({ id, card_id }: GameObject): GameAction => ({ type: "PlayLand", data: { object_id: id, card_id } });
const offer = (...cards: GameObject[]) => ({
  legalActionsByObject: Object.fromEntries(cards.map((card) => [card.id, [card === FOREST ? land(card) : cast(card)]])),
});

const GAME = gameStateFactory
  .withPlayers({ id: 0, hand: [11, 12, 13], graveyard: [21, 22] }, 1)
  .withObjects(WAVE, HOOF, FOREST, OMNATH, FLAMES, OPT, GIANT)
  .priority(0);
const ZONES = { command_zone: [20], exile: [23] };

const show = (gameState: GameState, store: Partial<Omit<GameStore, "gameState">> = {}) => {
  setGameStoreForTest({ gameState, legalActionsByObject: {}, gameMode: "ai", soloPractice: true, ...store });
  return render(<YourHand />);
};
const cards = () => within(screen.getByRole("region", { name: "Your hand" })).queryAllByRole("button");
const card = (name: string) => screen.getByRole("button", { name: new RegExp(`^${name}(,|$)`) });
const names = () => cards().map((button) => button.getAttribute("aria-label"));
const sent = () => vi.mocked(dispatchAction).mock.calls.map(([action]) => action);
const ui = () => useUiStore.getState();

beforeEach(() => act(() => useMultiplayerStore.setState({ activePlayerId: 0, isSpectator: false })));
afterEach(() => {
  cleanup();
  vi.clearAllMocks();
  act(() => {
    useGameStore.getState().reset();
    useGameStore.setState({ legalActionsByObject: {}, spellCosts: {} });
    useUiStore.setState(useUiStore.getInitialState(), true);
  });
});

describe("what lies in the hand", () => {
  it("starts with the commander, then the hand in its order, then what can be played from elsewhere", () => {
    show(GAME.build(ZONES), offer(WAVE, FLAMES, GIANT));

    expect(names()).toEqual([
      "Omnath, Locus of Mana, Commander, Creature, 3/3, costs 2 G, Can't be played now",
      "Genesis Wave, Sorcery, costs X G G G",
      "Craterhoof Behemoth, Creature, 5/5, costs 5 G G G, Can't be played now",
      "Forest, Land, Can't be played now",
      "Past in Flames, Graveyard, Sorcery, costs 3 R",
      "Bonecrusher Giant, Exile, Creature, 4/3, costs 2 R",
    ]);
  });

  describe("with a card that can be played from the top of the library", () => {
    const [TOP, SECOND] = [80, 81].map((id) => gameObjectFactory.land().named(id === 80 ? "Island" : "Swamp").withId(id).inLibrary().build());
    const game = (seen: { top: boolean; second?: boolean }) => {
      const state = GAME.withObjects(
        { ...TOP, display_visible_to_viewer: seen.top }, { ...SECOND, display_visible_to_viewer: seen.second ?? false },
      ).build(ZONES);
      return { ...state, players: state.players.map((player) => (player.id === 0 ? { ...player, library: [80, 81] } : player)) };
    };
    const offerLand = (...lands: GameObject[]) => ({ legalActionsByObject: Object.fromEntries(lands.map((card) => [card.id, [land(card)]])) });

    it("shows it last, says where it lies, and plays it with a click", async () => {
      show(game({ top: true }), offerLand(TOP));
      expect(names().at(-1)).toBe("Island, Library, Land");

      await userEvent.click(card("Island"));
      expect(sent()).toEqual([land(TOP)]);
    });

    it.each([
      ["the player doesn't see the card", { top: false }, [TOP]],
      ["the engine offers nothing for it", { top: true }, []],
      ["it is not on top", { top: false, second: true }, [SECOND]],
    ])("shows nothing of the library while %s", (_why, seen, offered) => {
      show(game(seen), offerLand(...offered));

      expect(names()).toHaveLength(4);
      expect(names().join()).not.toMatch(/Library|Island|Swamp/);
    });
  });

  it("shows what a card costs now, not what is printed on it", () => {
    show(GAME.build(), { ...offer(HOOF), spellCosts: { 12: { type: "Cost", shards: ["Green"], generic: 1 } } });

    expect(card("Craterhoof Behemoth")).toHaveAccessibleName("Craterhoof Behemoth, Creature, 5/5, costs 1 G");
  });

  it.each([
    ["six", cost(0, ...Array<string>(6).fill("Green")), "GGGGGG"],
    ["a number and five", cost(3, "White", "Blue", "Black", "Red", "Green"), "3WUBRG"],
    ["eight equal", cost(0, ...Array<string>(8).fill("Green")), "G×8"],
    ["nine of two kinds and a number", cost(12, ...Array<string>(5).fill("Black"), ...Array<string>(3).fill("Red")), "12B×5R×3"],
    ["ten of five kinds", cost(0, "White", "White", "Blue", "Blue", "Black", "Black", "Red", "Red", "Green", "Green"), "WWUUBBRRGG"],
  ])("leaves no sign of a long cost out: %s", (_what, price, signs) => {
    const dear = gameObjectFactory.instant().named("Dear").inHand().withId(14).build(price);
    show(gameStateFactory.withPlayers({ id: 0, hand: [14] }, 1).withObjects(dear).priority(0).build());

    expect(card("Dear")).toHaveTextContent(`Dear${signs}Instant`);
  });

  it("leaves out the card that is being cast", () => {
    show(GAME.waitingFor(targetSelectionWaitingForFactory.withData({
      player: 0, pending_cast: { object_id: 11, card_id: 11, ability: { targets: [] }, cost: WAVE.mana_cost } as never,
    }).build()).build());
    expect(names().map((name) => name!.split(",")[0])).toEqual(["Craterhoof Behemoth", "Forest"]);
    cleanup();

    show(GAME.withStack(buildStackEntry({ id: 12, source_id: 12, controller: 0 })).build({
      derived: { stack_entry_details: { 12: { source_name: "Craterhoof Behemoth", kind_label: "Spell", is_pending: true } } } as never,
    }));
    expect(names().map((name) => name!.split(",")[0])).toEqual(["Genesis Wave", "Forest"]);
  });

  it("says that it is empty", () => {
    show(gameStateFactory.withPlayers(0, 1).priority(0).build());

    expect(screen.getByRole("region", { name: "Your hand" })).toHaveTextContent("No cards in hand");
  });
});

describe("a click on a card", () => {
  it("plays it once, also when it is clicked twice quickly", async () => {
    show(GAME.build(), offer(WAVE, HOOF, FOREST));

    await userEvent.dblClick(card("Forest"));

    expect(sent()).toEqual([land(FOREST)]);
  });

  it("does not play the card that has moved up under the second click", () => {
    show(GAME.build(), offer(WAVE, HOOF));

    fireEvent.click(card("Genesis Wave"), { detail: 1 });
    fireEvent.click(card("Craterhoof Behemoth"), { detail: 2 });

    expect(sent()).toEqual([cast(WAVE)]);
  });

  it("casts the commander, and cards from other zones", async () => {
    show(GAME.build(ZONES), offer(OMNATH, FLAMES, GIANT));
    for (const name of ["Omnath, Locus of Mana", "Past in Flames", "Bonecrusher Giant"]) fireEvent.click(card(name), { detail: 1 });

    expect(sent()).toEqual([cast(OMNATH), cast(FLAMES), cast(GIANT)]);
  });

  it("only shows a card that can't be played now", () => {
    show(GAME.build(), offer(WAVE));

    fireEvent.click(card("Craterhoof Behemoth"), { detail: 1 });

    expect(sent()).toEqual([]);
    expect(ui()).toMatchObject({ inspectedObjectId: 12, selectedObjectId: 12 });
  });

  it("plays nothing while the game waits for something else", () => {
    show(GAME.declareAttackers({ player: 0 }).build(), offer(WAVE));

    fireEvent.click(card("Genesis Wave"), { detail: 1 });

    expect(sent()).toEqual([]);
    expect(card("Genesis Wave")).toHaveAccessibleName("Genesis Wave, Sorcery, costs X G G G, Can't be played now");
  });
});

it("does not draw the hand again while the pointer goes from card to card", () => {
  setGameStoreForTest({ gameState: GAME.build(), ...offer(WAVE) });
  const drawn = vi.fn();
  render(<Profiler id="hand" onRender={drawn}><YourHand /></Profiler>);
  drawn.mockClear();

  for (const name of ["Genesis Wave", "Forest"]) {
    fireEvent.pointerEnter(card(name).closest("[data-card-hover]")!, { pointerType: "mouse" });
  }

  expect(ui().inspectedObjectId).toBe(13);
  expect(drawn).not.toHaveBeenCalled();
});
