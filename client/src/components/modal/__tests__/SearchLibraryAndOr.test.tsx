/** "Search your library and/or graveyard": one window that starts at the graveyard and can open the library. */
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { WaitingFor, Zone } from "../../../adapter/types.ts";
import { useGameStore } from "../../../stores/gameStore.ts";
import { useMultiplayerStore } from "../../../stores/multiplayerStore.ts";
import { buildGameObject } from "../../../test/factories/gameObjectFactory.ts";
import { buildGameState, buildPlayer } from "../../../test/factories/gameStateFactory.ts";
import { setWindowSize } from "../../../test/helpers/windowSize.ts";
import { QuestionGuard } from "../../table/QuestionGuard.tsx";
import { CardChoiceModal } from "../CardChoiceModal.tsx";
import { DialogSurfaceCtx, type DialogSurface } from "../dialogSurface.ts";

const dispatchMock = vi.fn();
vi.mock("../../../hooks/useGameDispatch.ts", () => ({ useGameDispatch: () => dispatchMock }));

type Search = Extract<WaitingFor, { type: "SearchChoice" }>["data"];

const CARDS: Record<number, [string, Zone]> = {
  42: ["Grizzly Bears", "Graveyard"],
  43: ["Rune of Might", "Hand"],
  44: ["Craterhoof Behemoth", "Library"],
};
const CLOSED: Partial<Search> = { cards: [42], other_zones: ["Graveyard"], unopened_library: { owner: 0 } };
const OPENED: Partial<Search> = { cards: [42, 44], other_zones: ["Graveyard"], library_owner: 0, allows_partial_find: true };
const OPEN = { type: "DecideOptionalEffect", data: { accept: true } };

function show(data: Partial<Search>) {
  const waitingFor: WaitingFor = { type: "SearchChoice", data: { player: 0, cards: [], count: 1, ...data } };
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
  <QuestionGuard><DialogSurfaceCtx value={surface}><CardChoiceModal /></DialogSurfaceCtx></QuestionGuard>;
function open(data: Partial<Search>, surface: DialogSurface = "overlay") {
  show(data);
  return render(prompts(surface));
}

const title = () => screen.getByRole("dialog").getAttribute("aria-labelledby");
const heading = () => document.getElementById(title()!)?.textContent;
const openLibrary = () => screen.queryByRole("button", { name: "Search library too (shuffles it)" });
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
    open(CLOSED, surface);
    expect(heading()).toBe("Search Graveyard");
    expect(screen.queryByLabelText(/Craterhoof/)).toBeNull();
    const confirm = screen.getByRole("button", { name: "Confirm" });
    expect(confirm).toBeDisabled();

    fireEvent.click(card("Grizzly Bears"));
    fireEvent.click(confirm);
    expect(dispatchMock.mock.calls).toEqual([[{ type: "SelectCards", data: { cards: [42] } }]]);
  });

  it("opens the library with a button that says what it costs, and goes on with both zones", () => {
    const { rerender } = open(CLOSED, surface);
    fireEvent.click(card("Grizzly Bears"));
    fireEvent.click(openLibrary()!);
    expect(dispatchMock.mock.calls).toEqual([[OPEN]]);

    show(OPENED);
    rerender(prompts(surface));
    expect(heading()).toBe("Search Library");
    expect(openLibrary()).toBeNull();
    // Nothing is chosen yet, and only the card that isn't in the library says where it is.
    expect(card("Grizzly Bears")).toHaveTextContent(/^Graveyard$/);
    expect(card("Craterhoof Behemoth")).toHaveTextContent(/^$/);
    fireEvent.click(card("Craterhoof Behemoth"));
    fireEvent.click(screen.getByRole("button", { name: "Confirm" }));
    expect(dispatchMock).toHaveBeenLastCalledWith({ type: "SelectCards", data: { cards: [44] } });
  });

  it("asks also where nothing fits, and says so", () => {
    open({ ...CLOSED, cards: [], count: 0 }, surface);
    expect(screen.getByText("No card here fits")).toBeInTheDocument();
    expect(openLibrary()).toBeEnabled();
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
    const { unmount } = open(CLOSED, surface);
    expect(screen.queryByRole("button", { name: "Take nothing" })).toBeNull();
    unmount();
    open(OPENED, surface);
    expect(screen.getByRole("button", { name: "Take nothing" })).toBeEnabled();
    fireEvent.click(card("Grizzly Bears"));
    expect(screen.queryByRole("button", { name: "Take nothing" })).toBeNull();
    expect(screen.getByRole("button", { name: "Confirm" })).toBeEnabled();
  });

  it("does not take the second click of a double click for an answer to the opened library", () => {
    const { rerender } = open(CLOSED, surface);
    fireEvent.pointerDown(openLibrary()!);
    fireEvent.click(openLibrary()!, { detail: 1 });
    show(OPENED);
    rerender(prompts(surface));
    const nothing = screen.getByRole("button", { name: "Take nothing" });
    fireEvent.pointerDown(nothing);
    fireEvent.click(nothing, { detail: 2 });
    expect(dispatchMock.mock.calls).toEqual([[OPEN]]);
    fireEvent.pointerDown(nothing);
    fireEvent.click(nothing, { detail: 1 });
    expect(dispatchMock).toHaveBeenLastCalledWith({ type: "SelectCards", data: { cards: [] } });
  });
});

it.each<[string, Partial<Search>, string]>([
  ["a closed library and a hand", { cards: [42, 43], other_zones: ["Graveyard", "Hand"], unopened_library: { owner: 0 } }, "Search Graveyard and Hand"],
  ["a hand alone", { cards: [43], other_zones: ["Hand"], unopened_library: { owner: 0 } }, "Search Hand"],
  ["a library that may not be searched", { cards: [42], other_zones: ["Graveyard"] }, "Search Graveyard"],
  ["a library alone", { cards: [44], library_owner: 0 }, "Search Library"],
  ["a save from before", { cards: [44] }, "Search Library"],
])("names the searched zones: %s", (_name, data, expected) => {
  open(data);
  expect(heading()).toBe(expected);
  expect(openLibrary() !== null).toBe(data.unopened_library !== undefined);
});

it("marks each card where graveyard and hand are searched together", () => {
  open({ cards: [42, 43], other_zones: ["Graveyard", "Hand"], unopened_library: { owner: 0 } });
  expect(card("Grizzly Bears")).toHaveTextContent("Graveyard");
  expect(card("Rune of Might")).toHaveTextContent("Hand");
});

it("keeps both buttons in the one line of a short screen", () => {
  restoreWindow = setWindowSize(844, 390);
  open(CLOSED);
  expect(heading()).toContain("Search Graveyard");
  fireEvent.click(openLibrary()!);
  expect(dispatchMock.mock.calls).toEqual([[OPEN]]);
});
