import { act, cleanup, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { GameState, ManaType, ManaUnit } from "../../../adapter/types";
import { useGameStore, type GameStore } from "../../../stores/gameStore";
import { useMultiplayerStore } from "../../../stores/multiplayerStore";
import { gameObjectFactory } from "../../../test/factories/gameObjectFactory";
import { buildTargetSelectionProgress, gameStateFactory } from "../../../test/factories/gameStateFactory";
import { setGameStoreForTest } from "../../../test/helpers/gameStoreHelpers";
import { YourLine } from "../YourLine";

const mana = (color: ManaType, count: number, restrictions: ManaUnit["restrictions"] = []): ManaUnit[] =>
  Array.from({ length: count }, (_, index) => ({ color, restrictions, pip_id: index, source_id: 1 }) as unknown as ManaUnit);

const OMNATH = gameObjectFactory.commander().named("Omnath, Locus of Mana").ownedBy(0).withId(60).build();
const THEIRS = gameObjectFactory.commander().named("Kenrith, the Returned King").ownedBy(1).withId(61).build();
const GAME = gameStateFactory
  .withPlayers({ id: 0, life: 38, library: [1, 2, 3], graveyard: [4, 5] }, 1)
  .withObjects(OMNATH, THEIRS, gameObjectFactory.named("Exiled").withId(6).inExile().build())
  .priority(0);
const withMana = (game: GameState, ...units: ManaUnit[]): GameState =>
  ({ ...game, players: game.players.map((player) => (player.id === 0 ? { ...player, mana_pool: { mana: units } } : player)) });

const onViewZone = vi.fn();
const dispatch = vi.fn<GameStore["dispatch"]>(async () => []);
function show(gameState: GameState) {
  setGameStoreForTest({ gameState, dispatch, gameMode: "ai" });
  return render(<YourLine onViewZone={onViewZone} />);
}
const line = () => screen.getByRole("region", { name: "You" });

beforeEach(() => act(() => useMultiplayerStore.setState({ activePlayerId: 0, isSpectator: false })));
afterEach(() => {
  cleanup();
  vi.clearAllMocks();
  act(() => useGameStore.getState().reset());
});

it("shows the player's life, where the page's other layers look for it", () => {
  show(GAME.build());

  expect(line()).toHaveTextContent(/^You38life/);
  expect(document.querySelector("[data-player-hud='0'] [data-life-total='0']")).toHaveTextContent("38");
  expect(screen.getByTestId("player-area-0")).toContainElement(screen.getByText("38"));
});

describe("mana", () => {
  it("is counted by color, and mana that can't pay for everything stands apart", () => {
    show(withMana(GAME.build(), ...mana("Green", 11), ...mana("Colorless", 2, ["OnlyForXCosts"]), ...mana("Green", 1, ["OnlyForXCosts"])));

    expect(screen.getAllByText(/mana/).map((text) => text.textContent)).toEqual([
      "11 green mana", expect.stringMatching(/^1 green mana \(.+\)$/), expect.stringMatching(/^2 colorless mana \(.+\)$/),
    ]);
  });

  it("is a symbol and a number for each of three colors or more, which leaves room for the rest", () => {
    show(withMana(GAME.build(), ...mana("White", 1), ...mana("Blue", 2), ...mana("Green", 12, ["OnlyForXCosts"])));

    const pips = [...document.querySelectorAll("[data-mana]")];
    expect(pips.map((pip) => pip.querySelector("[aria-hidden]")!.textContent)).toEqual(["W1", "U2", "G12*"]);
    expect(pips.map((pip) => pip.getAttribute("title"))).toEqual([
      "1 white mana", "2 blue mana", expect.stringMatching(/^12 green mana \(.+\)$/),
    ]);
    // The same in words, for a screen reader.
    expect(pips.map((pip) => pip.querySelector(".sr-only")!.textContent)).toEqual(pips.map((pip) => pip.getAttribute("title")));
  });

  it("is not mentioned while the player has none", () => {
    show(GAME.build());
    expect(screen.queryByText(/mana/)).toBeNull();
  });
});

it("opens the library, the graveyard and exile in their windows", async () => {
  show(GAME.build({ exile: [6] }));

  await userEvent.click(within(line()).getByRole("button", { name: "Library 3" }));
  await userEvent.click(within(line()).getByRole("button", { name: "Graveyard 2" }));
  await userEvent.click(within(line()).getByRole("button", { name: "Exile 1" }));

  expect(onViewZone.mock.calls.map(([zone, seat]) => [zone, seat])).toEqual([["library", 0], ["graveyard", 0], ["exile", 0]]);
});

describe("how often the commander was cast", () => {
  it.each([[undefined, "Commander not cast yet"], [1, "Commander cast once"], [2, "Commander cast twice"], [3, "Commander cast 3 times"]])(
    "%s: %s", (count, text) => {
      show(GAME.build({ commander_cast_count: count === undefined ? {} : { 60: count, 61: 7 } }));
      expect(line()).toHaveTextContent(new RegExp(`${text}$`));
    });

  it("is said of each of two commanders", () => {
    const tymna = gameObjectFactory.commander().named("Tymna the Weaver").ownedBy(0).withId(62).build();
    show(GAME.build({ objects: { 62: tymna }, commander_cast_count: { 60: 2 } }));

    expect(line()).toHaveTextContent(/Omnath cast twice.*Tymna the Weaver not cast yet$/);
  });

  it("is left out in a game without one", () => {
    show(gameStateFactory.withPlayers(0, 1).priority(0).build());
    expect(line()).not.toHaveTextContent(/cast/i);
  });
});

it("can be chosen as a target, like an opponent", async () => {
  show(GAME.targetSelection({
    player: 0, selection: buildTargetSelectionProgress({ current_legal_targets: [{ Player: 0 }] }),
  }).build());

  await userEvent.click(within(line()).getByRole("button", { name: "You, 38 life, Can be chosen" }));

  expect(dispatch).toHaveBeenCalledExactlyOnceWith({ type: "ChooseTarget", data: { target: { Player: 0 } } });

  // Nor does a double click answer twice: the next target would be the same.
  await userEvent.dblClick(within(line()).getByRole("button", { name: "You, 38 life, Can be chosen" }));
  expect(dispatch).toHaveBeenCalledTimes(2);
});

it("names counters on the player and what the player holds", () => {
  const game = GAME.build({ monarch: 0 });
  show({ ...game, players: game.players.map((player) => (player.id === 0 ? { ...player, energy: 4 } : player)) });

  expect(line()).toHaveTextContent(/4 energy counters.*Monarch/);
});
