/**
 * Whoever watches a game leaves everything as it was: whatever is clicked or pressed in a replay, the settings for the
 * player's own games and the saved games stay the same. Only the log panel remembers whether it is open.
 */
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter, Route, Routes } from "react-router";
import { afterEach, beforeEach, expect, it, vi } from "vitest";

import type { GameObject } from "../../adapter/types";
import { useGameStore } from "../../stores/gameStore";
import { useMultiplayerStore } from "../../stores/multiplayerStore";
import { usePreferencesStore, type MultiplayerBoardLayout, type SoloView } from "../../stores/preferencesStore";
import { useReplayStore } from "../../stores/replayStore";
import { useUiStore } from "../../stores/uiStore";
import { gameObjectFactory } from "../../test/factories/gameObjectFactory";
import { gameStateFactory } from "../../test/factories/gameStateFactory";
import { FakeBotLab, runHeader } from "../../test/helpers/fakeBotLab";
import { setWindowSize } from "../../test/helpers/windowSize";
import { ReplayPage } from "../ReplayPage";

const adapter = vi.hoisted(() => ({ state: null as unknown }));
vi.mock("../../adapter/replay-adapter", () => ({
  ReplayAdapter: vi.fn().mockImplementation(function () {
    return {
      initialize: async () => {},
      loadReplay: async () => 3,
      header: async () => ({}),
      seek: async () => adapter.state,
      dispose: () => {},
    };
  }),
}));
vi.mock("../../audio/useAudioContext", () => ({ useAudioContext: () => undefined }));

/** A board with something of everything: more lands and artifacts than fit, cards in hand, graveyards and exile. */
function fullState(opponents: number) {
  let id = 0;
  const cards: GameObject[] = [];
  const deal = (player: number, factory: typeof gameObjectFactory, names: string[]) => names.map((name) => {
    const card = factory.withId(++id).ownedBy(player).controlledBy(player).named(name).build();
    // The engine gives a replay as its first player sees it, and marks each card that this player may see.
    card.display_visible_to_viewer = player === 0 || card.zone !== "Hand";
    cards.push(card);
    return card.id;
  });
  const names = (kind: string, count: number) => Array.from({ length: count }, (_, i) => `${kind} ${i + 1}`);
  const seats = Array.from({ length: opponents + 1 }, (_, player) => {
    const hand = deal(player, gameObjectFactory.instant().inHand(), names("Spell", 5));
    const graveyard = deal(player, gameObjectFactory.instant().inGraveyard(), names("Burnt", 3));
    const exile = deal(player, gameObjectFactory.instant().inExile(), names("Gone", 2));
    deal(player, gameObjectFactory.land().onBattlefield(), names("Land", 12));
    deal(player, gameObjectFactory.artifact().onBattlefield(), names("Relic", 12));
    deal(player, gameObjectFactory.creature(2, 2).onBattlefield(), names("Goblin", 14));
    const [commander] = deal(player, gameObjectFactory.creature(3, 3).legendary().commander().inCommandZone(), ["Leader"]);
    return { player, hand, graveyard, exile, commander };
  });
  return {
    ...gameStateFactory.commander()
      .withPlayers(...seats.map(({ player, hand, graveyard }) => ({ id: player, life: 40, hand, graveyard, library: [] })))
      .withObjects(...cards).activePlayer(opponents > 1 ? 1 : 0).inPhase("PreCombatMain").onTurn(4).priority(0).build(),
    battlefield: cards.filter(({ zone }) => zone === "Battlefield").map((card) => card.id),
    exile: seats.flatMap(({ exile }) => exile),
    command_zone: seats.map(({ commander }) => commander),
  };
}

const PREFERENCES = "phase-preferences";
/** All that outlives the replay, but for the log panel: each setting, and each other entry of the browser's storage. */
function kept(): Map<string, string> {
  const { state } = JSON.parse(localStorage.getItem(PREFERENCES)!) as { state: Record<string, unknown> };
  const { logPanelLastChoice: _, ...settings } = state;
  return new Map([
    ...Object.entries(settings).map(([key, value]) => [key, JSON.stringify(value)] as const),
    ...[localStorage, sessionStorage].flatMap((storage) =>
      Object.keys(storage).filter((key) => key !== PREFERENCES).map((key) => [key, storage.getItem(key)!] as const)),
  ]);
}
function changes(before: Map<string, string>, after: Map<string, string>): string[] {
  return [...new Set([...before.keys(), ...after.keys()])].filter((key) => before.get(key) !== after.get(key));
}

const CONTROLS = "button, select, input, a[href], [role=button], [role=menuitem], [role=radio], [role=tab], [role=switch], "
  + "[data-object-id], [data-hand-card], [data-player-hand]";
/** Leaving ends the replay, and the log panel may remember. */
const LEFT_OUT = /^(Back to the results|Log)$/;

/** Uses every control, and before the others those that it brings: the content of a menu is gone with the next click. */
async function useEverything(before: Map<string, string>): Promise<{ used: string[]; changing: string[] }> {
  const user = userEvent.setup({ pointerEventsCheck: 0 });
  const used: string[] = [], changing: string[] = [];
  const nameOf = (control: HTMLElement) =>
    `${control.tagName} ${control.getAttribute("aria-label") ?? control.dataset.objectId ?? control.textContent}`.trim();
  const present = () => [...document.querySelectorAll<HTMLElement>(CONTROLS)].filter((control) =>
    !control.closest("[aria-label='Game log panel']") && !LEFT_OUT.test(control.textContent ?? ""));
  let last = before;
  const check = (what: string) => {
    const now = kept();
    const changed = changes(last, now);
    if (changed.length > 0) changing.push(`${what} changes ${changed.join(", ")}`);
    last = now;
  };
  const waiting = present();
  while (waiting.length > 0) {
    const control = waiting.shift()!;
    const name = nameOf(control);
    if (!control.isConnected || used.includes(name)) continue;
    used.push(name);
    const known = new Set(present());
    if (control instanceof HTMLSelectElement) {
      for (const option of [...control.options]) fireEvent.change(control, { target: { value: option.value } });
    } else {
      await user.click(control);
    }
    check(name);
    // What closes a list again comes after what is in it.
    const isClose = (other: HTMLElement) => /^Close/.test(other.getAttribute("aria-label") ?? other.textContent ?? "");
    const brought = present().filter((other) => !known.has(other));
    waiting.unshift(...brought.filter((other) => !isClose(other)), ...brought.filter(isClose));
  }
  for (const key of ["{Escape}", "{Enter}", " ", "{Tab}", ..."abcdefghijklmnopqrstuvwxyz0123456789?/", "{F2}", "{F11}", "{Control>}z{/Control}"]) {
    await user.keyboard(key);
    check(`key ${key}`);
  }
  return { used, changing };
}

async function watch() {
  render(
    <MemoryRouter initialEntries={["/replay?run=1-1&game=12"]}>
      <Routes>
        <Route path="/replay" element={<ReplayPage />} />
      </Routes>
    </MemoryRouter>,
  );
  await waitFor(() => expect(screen.getByRole("region", { name: "Replay" })).toBeInTheDocument());
  await act(() => useReplayStore.getState().seek(2));
}

let restoreWindow = () => {};
beforeEach(() => {
  const lab = new FakeBotLab();
  lab.runs = [runHeader({ id: "1-1" })];
  lab.replay = { status: 200, body: { replay: {}, log: [[], [], []], turn_starts: [1, 2], matches: "Different" } };
  vi.stubGlobal("fetch", (path: string, init?: RequestInit) =>
    path.startsWith("/solo/") ? lab.fetch(path, init) : Promise.reject(new TypeError("no network")));
});
afterEach(() => {
  cleanup();
  useReplayStore.getState().unload();
  useGameStore.setState({ soloPractice: false, practiceMarked: false });
  restoreWindow();
  vi.unstubAllGlobals();
});

it.each([
  ["the table", "table", [1536, 864], 1],
  ["the table with three opponents", "table", [1536, 864], 3],
  ["the classic board", "classic", [1536, 864], 1],
  ["the classic board with three opponents", "classic", [1536, 864], 3],
  ["the classic board with one of three opponents in view", "classic", [1536, 864], 3, "focused"],
  ["the classic board in a low window", "classic", [1280, 600], 1],
  ["the classic board on a phone", "classic", [390, 844], 1],
  ["the classic board on a phone with three opponents", "classic", [390, 844], 3],
] as [string, SoloView, [number, number], number, MultiplayerBoardLayout?][])(
  "changes nothing on %s", async (_, soloView, size, opponents, multiplayerBoardLayout = "auto") => {
  restoreWindow = setWindowSize(...size);
  usePreferencesStore.setState({ soloView, multiplayerBoardLayout, followActiveOpponent: true, phaseStops: [] });
  // Left from the solo game before it.
  useGameStore.setState({ soloPractice: true, practiceMarked: true });
  // This store writes itself down at its first change, whatever that is.
  useMultiplayerStore.setState({});
  adapter.state = fullState(opponents);
  const before = kept();
  expect(before.get("phaseStops")).toBe("[]");
  await watch();

  const { used, changing } = await useEverything(before);

  expect(changing).toEqual([]);
  expect(used.filter((name) => /stop set|phase stop|^BUTTON Solo/i.test(name))).toEqual([]);
  // It did look: the steps of the replay, the cards and the piles are among them.
  expect(used).toContain("BUTTON Next turn");
  expect(used.length).toBeGreaterThan(10);
}, 120_000);

it("shows a card of the hand large on the classic board", async () => {
  restoreWindow = setWindowSize(1536, 864);
  usePreferencesStore.setState({ soloView: "classic" });
  adapter.state = fullState(1);
  await watch();
  const [card] = document.querySelectorAll<HTMLElement>("[data-player-hand] [data-card-hover]");

  await userEvent.setup().hover(card);
  await waitFor(() => expect(document.querySelector("[data-card-preview]")).toHaveTextContent("Spell 1"));
});

it("opens the hand on a phone, and leaves it closed for the next game", async () => {
  restoreWindow = setWindowSize(390, 844);
  usePreferencesStore.setState({ soloView: "classic" });
  adapter.state = fullState(1);
  await watch();

  await userEvent.setup().click(document.querySelector("[data-player-hand]")!);
  const hand = await screen.findByRole("dialog");
  expect(hand).toHaveTextContent("Hand (5)");
  // How it is sorted is a setting of the player's games, and a recorded hand has its order.
  expect(hand.querySelector("select")).toBeNull();
  expect(within(hand).queryByRole("button", { name: /^Move/ })).toBeNull();

  act(() => useReplayStore.getState().unload());
  expect(useUiStore.getState().mobileHandOpen).toBe(false);
});
