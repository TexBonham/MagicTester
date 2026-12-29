import { act, cleanup, renderHook, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { deleteDeck, captureSavedDeck, loadSavedDeckPlan, saveDeckOrigins, STORAGE_KEY_PREFIX } from "../../constants/storage";
import { adoptFeedDeck } from "../../services/feedService";
import type { GamePlan } from "../../services/gamePlan";
import {
  installFifoWebLocks,
  installRefusingWebLocks,
  resetSavedDeckLibraryForTests,
  testSavedDeckTxn,
  uninstallWebLocks,
} from "../../test/helpers/webLocks";
import { useGamePlan } from "../useGamePlan";

const early = (...cards: string[]): GamePlan => ({ rules: cards.map((card) => ({ type: "PlayEarly", card })) });
const saveDeck = (name: string, gamePlan?: GamePlan) =>
  localStorage.setItem(STORAGE_KEY_PREFIX + name, JSON.stringify({ main: [{ name: "Mountain", count: 99 }], sideboard: [], gamePlan }));

function open(name: string | null) {
  const { result, rerender, unmount } = renderHook(({ deck }) => useGamePlan(deck), { initialProps: { deck: name } });
  return {
    shown: () => result.current.gamePlan,
    change: (plan: GamePlan) => act(() => result.current.changePlan(plan)),
    choose: (deck: string) => rerender({ deck }),
    leave: unmount,
  };
}

beforeEach(async () => {
  sessionStorage.clear();
  installFifoWebLocks();
  await resetSavedDeckLibraryForTests();
});
afterEach(() => {
  cleanup();
  uninstallWebLocks();
});

describe("useGamePlan", () => {
  it("has none without a deck, and an empty one for a deck without a plan", () => {
    expect(open(null).shown()).toBeNull();
    saveDeck("Goblins");
    expect(open("Goblins").shown()).toEqual({ deckName: "Goblins", plan: { rules: [] }, keeping: "withDeck" });
  });

  it("shows a change at once and writes it with the deck", async () => {
    saveDeck("Goblins", early("Krenko, Mob Boss"));
    saveDeck("Elves", early("Ezuri, Renegade Leader"));
    const page = open("Goblins");
    expect(page.shown()?.plan).toEqual(early("Krenko, Mob Boss"));

    page.change(early("Goblin Guide", "Krenko, Mob Boss"));
    page.change(early("Goblin Guide"));
    expect(page.shown()).toEqual({ deckName: "Goblins", plan: early("Goblin Guide"), keeping: "withDeck" });
    await waitFor(() => expect(loadSavedDeckPlan("Goblins")).toEqual(early("Goblin Guide")));

    page.choose("Elves");
    expect(page.shown()?.plan).toEqual(early("Ezuri, Renegade Leader"));
    page.choose("Goblins");
    expect(page.shown()?.plan).toEqual(early("Goblin Guide"));
  });

  it("keeps the plan of a deck from a feed for this visit, and writes nothing into the deck", async () => {
    saveDeck("Goblins");
    saveDeckOrigins({ Goblins: "daily" });
    const page = open("Goblins");
    page.change(early("Krenko, Mob Boss"));
    expect(page.shown()).toEqual({ deckName: "Goblins", plan: early("Krenko, Mob Boss"), keeping: "feedDeck" });
    page.leave();

    expect(open("Goblins").shown()).toMatchObject({ plan: early("Krenko, Mob Boss"), keeping: "feedDeck" });
    expect(loadSavedDeckPlan("Goblins")).toBeNull();
  });

  it("goes on with that plan when the player saves such a deck as his own", async () => {
    saveDeck("Goblins");
    saveDeckOrigins({ Goblins: "daily" });
    const page = open("Goblins");
    page.change(early("Krenko, Mob Boss"));
    await act(async () => void await adoptFeedDeck("Goblins", "My goblins"));

    expect(page.shown()).toEqual({ deckName: "Goblins", plan: early("Krenko, Mob Boss"), keeping: "withDeck" });
    page.choose("My goblins");
    expect(page.shown()).toEqual({ deckName: "My goblins", plan: early("Krenko, Mob Boss"), keeping: "withDeck" });
  });

  it("keeps the plan of a deck that is deleted meanwhile for this visit, and doesn't bring the deck back", async () => {
    saveDeck("Goblins", early("Krenko, Mob Boss"));
    const page = open("Goblins");
    act(() => deleteDeck(testSavedDeckTxn, captureSavedDeck("Goblins")));
    expect(page.shown()).toEqual({ deckName: "Goblins", plan: early("Krenko, Mob Boss"), keeping: "noDeck" });

    page.change(early("Goblin Guide"));
    page.leave();
    expect(open("Goblins").shown()).toMatchObject({ plan: early("Goblin Guide"), keeping: "noDeck" });
    expect(captureSavedDeck("Goblins").raw).toBeNull();

    // A new deck of that name is another deck.
    saveDeck("Goblins");
    expect(open("Goblins").shown()).toMatchObject({ plan: { rules: [] }, keeping: "withDeck" });
  });

  it("says so when a change can't be written, and tries again with the next one", async () => {
    saveDeck("Goblins", early("Krenko, Mob Boss"));
    const page = open("Goblins");
    installRefusingWebLocks(new DOMException("Refused", "SecurityError"));
    page.change(early("Goblin Guide"));
    await waitFor(() => expect(page.shown()).toMatchObject({ plan: early("Goblin Guide"), keeping: "notSaved" }));
    expect(loadSavedDeckPlan("Goblins")).toEqual(early("Krenko, Mob Boss"));

    installFifoWebLocks();
    page.change(early("Goblin Guide", "Goblin King"));
    await waitFor(() => expect(loadSavedDeckPlan("Goblins")).toEqual(early("Goblin Guide", "Goblin King")));
    expect(page.shown()?.keeping).toBe("withDeck");
  });

  it("follows what another tab does with the deck", () => {
    saveDeck("Goblins", early("Krenko, Mob Boss"));
    const page = open("Goblins");
    saveDeck("Goblins", early("Goblin Guide"));
    act(() => void window.dispatchEvent(new StorageEvent("storage", { key: `${STORAGE_KEY_PREFIX}Goblins` })));
    expect(page.shown()?.plan).toEqual(early("Goblin Guide"));
  });

  it("survives a visit store that somebody has damaged", () => {
    saveDeckOrigins({ Goblins: "daily" });
    for (const damaged of ["{", "null", "[]", '{"Goblins":5}', '{"Goblins":{"rules":[5]}}']) {
      sessionStorage.setItem("phase-visit-game-plans", damaged);
      expect(open("Goblins").shown()?.plan).toEqual({ rules: [] });
    }
  });
});
