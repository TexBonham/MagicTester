/** "Search your library and/or graveyard": the player says which of them to search, and one window shows the cards of all of them. */
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { WaitingFor, Zone } from "../../../adapter/types.ts";
import i18n from "../../../i18n";
import { useGameStore } from "../../../stores/gameStore.ts";
import { useMultiplayerStore } from "../../../stores/multiplayerStore.ts";
import { buildGameObject } from "../../../test/factories/gameObjectFactory.ts";
import { buildGameState, buildPlayer } from "../../../test/factories/gameStateFactory.ts";
import { setWindowSize } from "../../../test/helpers/windowSize.ts";
import { QuestionGuard } from "../../table/QuestionGuard.tsx";
import { CardChoiceModal } from "../CardChoiceModal.tsx";
import { ChooseOneOfBranchModal } from "../ChooseOneOfBranchModal.tsx";
import { DialogSurfaceCtx, type DialogSurface } from "../dialogSurface.ts";

const dispatchMock = vi.fn();
vi.mock("../../../hooks/useGameDispatch.ts", () => ({ useGameDispatch: () => dispatchMock }));

type Search = Extract<WaitingFor, { type: "SearchChoice" }>["data"];

const CARDS: Record<number, [string, Zone]> = {
  42: ["Grizzly Bears", "Graveyard"],
  43: ["Rune of Might", "Hand"],
  44: ["Craterhoof Behemoth", "Library"],
};
const GRAVEYARD: Partial<Search> = { cards: [42], other_zones: ["Graveyard"] };
const BOTH: Partial<Search> = { cards: [42, 44], other_zones: ["Graveyard"], library_owner: 0, allows_partial_find: true };
/** An option as the engine sends it: a whole ability, whose zones are left out for the library alone. */
const option = (source_zones?: Zone[]) => ({ kind: "Spell", effect: { type: "SearchLibrary", count: 1, ...(source_zones && { source_zones }) } });
/** All zones that can be searched come first. The descriptions are the engine's, in English. */
const ZONE_QUESTION: WaitingFor = {
  type: "ChooseOneOfBranch",
  data: {
    player: 0, controller: 0, source_id: 1, branches: [option(["Library", "Graveyard"]), option(), option(["Graveyard"])],
    branch_descriptions: ["Search library and graveyard", "Search library", "Search graveyard"],
  },
};
const SEARCH_BOTH = { type: "ChooseBranch", data: { index: 0 } };

function show(asked: Partial<Search> | typeof ZONE_QUESTION) {
  const waitingFor: WaitingFor = "type" in asked ? asked : { type: "SearchChoice", data: { player: 0, cards: [], count: 1, ...asked } };
  const objects = Object.fromEntries(Object.entries(CARDS).map(([key, [name, zone]]) => {
    const id = Number(key);
    return [id, buildGameObject({
      id, card_id: id, name, zone, timestamp: id,
      card_types: { supertypes: [], core_types: ["Creature"], subtypes: [] },
      mana_cost: { type: "Cost", shards: [], generic: 1 },
    })];
  }));
  const gameState = buildGameState({
    players: [buildPlayer({ id: 0, library: [44] }), buildPlayer({ id: 1 })], objects, waiting_for: waitingFor,
  });
  useGameStore.setState({ gameMode: "online", gameState, waitingFor });
}
/** The window as the page draws it, inside the guard that both views have around their prompts. */
const prompts = (surface: DialogSurface) =>
  <QuestionGuard><DialogSurfaceCtx value={surface}><ChooseOneOfBranchModal /><CardChoiceModal /></DialogSurfaceCtx></QuestionGuard>;
function open(asked: Parameters<typeof show>[0], surface: DialogSurface = "overlay") {
  show(asked);
  return render(prompts(surface));
}

const title = () => screen.getByRole("dialog").getAttribute("aria-labelledby");
const heading = () => document.getElementById(title()!)?.textContent;
const searchBoth = () => screen.queryByRole("button", { name: "Search Library and Graveyard" });
const card = (name: string) => screen.getByLabelText(new RegExp(name)).closest("button")!;

let restoreWindow = () => {};
beforeEach(() => {
  dispatchMock.mockClear();
  useMultiplayerStore.setState({ activePlayerId: 0 });
});
afterEach(() => {
  cleanup();
  restoreWindow();
  restoreWindow = () => {};
});

describe.each<DialogSurface>(["overlay", "box"])("the search window as %s", (surface) => {
  it("takes a graveyard card with the clicks of any search", () => {
    open(GRAVEYARD, surface);
    expect(heading()).toBe("Search Graveyard");
    expect(screen.queryByLabelText(/Craterhoof/)).toBeNull();
    const confirm = screen.getByRole("button", { name: "Confirm" });
    expect(confirm).toBeDisabled();

    fireEvent.click(card("Grizzly Bears"));
    fireEvent.click(confirm);
    expect(dispatchMock.mock.calls).toEqual([[{ type: "SelectCards", data: { cards: [42] } }]]);
  });

  it("asks first which zones to search, and goes on with both", () => {
    const { rerender } = open(ZONE_QUESTION, surface);
    expect(screen.getAllByRole("button", { name: /^Search/ }).map((button) => button.textContent))
      .toEqual(["Search Library and Graveyard", "Search Library", "Search Graveyard"]);
    fireEvent.click(searchBoth()!);
    expect(dispatchMock.mock.calls).toEqual([[SEARCH_BOTH]]);

    show(BOTH);
    rerender(prompts(surface));
    expect(heading()).toBe("Search Library");
    expect(searchBoth()).toBeNull();
    // Nothing is chosen yet, and only the card that isn't in the library says where it is.
    expect(card("Grizzly Bears")).toHaveTextContent(/^Graveyard$/);
    expect(card("Craterhoof Behemoth")).toHaveTextContent(/^$/);
    fireEvent.click(card("Craterhoof Behemoth"));
    fireEvent.click(screen.getByRole("button", { name: "Confirm" }));
    expect(dispatchMock).toHaveBeenLastCalledWith({ type: "SelectCards", data: { cards: [44] } });
  });

  it("asks also where nothing fits, and says so", () => {
    open({ ...GRAVEYARD, cards: [], count: 0 }, surface);
    expect(screen.getByText("No card here fits")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Take nothing" }));
    expect(dispatchMock.mock.calls).toEqual([[{ type: "SelectCards", data: { cards: [] } }]]);
  });

  it("doesn't say so above cards that fit, where none of them may be taken", () => {
    // Nylea's Intervention with X = 0: "Search your library for up to X land cards".
    open({ cards: [44], count: 0, up_to: true, library_owner: 0 }, surface);
    expect(card("Craterhoof Behemoth")).toBeEnabled();
    expect(screen.queryByText("No card here fits")).toBeNull();
    expect(screen.getByText("Choose up to 0 cards")).toBeInTheDocument();
  });

  it("offers nothing only where the engine takes it", () => {
    const { unmount } = open(GRAVEYARD, surface);
    expect(screen.queryByRole("button", { name: "Take nothing" })).toBeNull();
    unmount();
    open(BOTH, surface);
    expect(screen.getByRole("button", { name: "Take nothing" })).toBeEnabled();
    fireEvent.click(card("Grizzly Bears"));
    expect(screen.queryByRole("button", { name: "Take nothing" })).toBeNull();
    expect(screen.getByRole("button", { name: "Confirm" })).toBeEnabled();
  });

  it("does not take the second click of a double click for an answer to the opened library", () => {
    const { rerender } = open(ZONE_QUESTION, surface);
    fireEvent.pointerDown(searchBoth()!);
    fireEvent.click(searchBoth()!, { detail: 1 });
    show(BOTH);
    rerender(prompts(surface));
    const nothing = screen.getByRole("button", { name: "Take nothing" });
    fireEvent.pointerDown(nothing);
    fireEvent.click(nothing, { detail: 2 });
    expect(dispatchMock.mock.calls).toEqual([[SEARCH_BOTH]]);
    fireEvent.pointerDown(nothing);
    fireEvent.click(nothing, { detail: 1 });
    expect(dispatchMock).toHaveBeenLastCalledWith({ type: "SelectCards", data: { cards: [] } });
  });
});

it.each<[string, Partial<Search>, string]>([
  ["a graveyard and a hand", { cards: [42, 43], other_zones: ["Graveyard", "Hand"] }, "Search Graveyard and Hand"],
  ["a hand alone", { cards: [43], other_zones: ["Hand"] }, "Search Hand"],
  ["a graveyard alone", { cards: [42], other_zones: ["Graveyard"] }, "Search Graveyard"],
  ["a library alone", { cards: [44], library_owner: 0 }, "Search Library"],
  ["a save from before", { cards: [44] }, "Search Library"],
])("names the searched zones: %s", (_name, data, expected) => {
  open(data);
  expect(heading()).toBe(expected);
});

it("marks each card where graveyard and hand are searched together", () => {
  open({ cards: [42, 43], other_zones: ["Graveyard", "Hand"] });
  expect(card("Grizzly Bears")).toHaveTextContent("Graveyard");
  expect(card("Rune of Might")).toHaveTextContent("Hand");
});

it("asks in the player's language", async () => {
  await i18n.changeLanguage("de");
  open(ZONE_QUESTION);
  expect(screen.getAllByRole("button", { name: /durchsuchen$/ }).map((button) => button.textContent))
    .toEqual(["Bibliothek und Friedhof durchsuchen", "Bibliothek durchsuchen", "Friedhof durchsuchen"]);
  await act(() => i18n.changeLanguage("en"));
});

it("shows the engine's own words for options that aren't zones", () => {
  const options = { ...ZONE_QUESTION.data, branches: [{}, {}], branch_descriptions: ["create a Food token", "draw a card"] };
  open({ type: "ChooseOneOfBranch", data: options } as typeof ZONE_QUESTION);
  expect(screen.getByRole("button", { name: "Create a Food token" })).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Draw a card" })).toBeInTheDocument();
});

it("asks, and names the zones, on a short screen too", () => {
  restoreWindow = setWindowSize(844, 390);
  const { rerender } = open(ZONE_QUESTION);
  fireEvent.click(searchBoth()!);
  expect(dispatchMock.mock.calls).toEqual([[SEARCH_BOTH]]);
  show(GRAVEYARD);
  rerender(prompts("overlay"));
  expect(heading()).toContain("Search Graveyard");
});
