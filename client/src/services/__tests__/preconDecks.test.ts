import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { savePreconDeck } from "../preconDecks";
import type { DeckEntry } from "../../hooks/useDecks";
import {
  captureSavedDeck,
  getDeckMeta,
  loadSavedDeckPlan,
  saveSavedDeckPlan,
  STORAGE_KEY_PREFIX,
  writeDraftAutosaveDeck,
} from "../../constants/storage";
import type { GamePlan } from "../gamePlan";
import {
  installFifoWebLocks,
  resetSavedDeckLibraryForTests,
  testSavedDeckTxn,
  uninstallWebLocks,
} from "../../test/helpers/webLocks";

beforeEach(async () => {
  localStorage.clear();
  installFifoWebLocks();
  await resetSavedDeckLibraryForTests();
});
afterEach(() => {
  uninstallWebLocks();
});

describe("savePreconDeck", () => {
  it("clears an autosave marker on the deck it overwrites", async () => {
    const result = await writeDraftAutosaveDeck("Sealed", "[Autosave] Sealed", "autosave-data");
    if (result.status === "skipped") throw new Error(`writeDraftAutosaveDeck skipped: ${result.reason}`);
    const name = result.value;
    const precon: DeckEntry = {
      name: "Precon", code: "SET", type: "Commander Deck", coveragePct: 100,
      mainBoard: [{ name: "Forest", count: 40 }],
      sideBoard: [],
      commander: undefined,
    };

    await savePreconDeck(name, precon, { type: "replace" });

    expect(getDeckMeta(name)?.autosaveSlot).toBeUndefined();
    const persisted = JSON.parse(localStorage.getItem(STORAGE_KEY_PREFIX + name) ?? "{}");
    expect(persisted.main).toEqual([{ name: "Forest", count: 40 }]);
  });

  // The deck list saves a ready-made deck again with every click on it.
  it("keeps the game plan of the deck whose cards it writes again", async () => {
    const precon: DeckEntry = {
      name: "Precon", code: "SET", type: "Commander Deck", coveragePct: 100,
      mainBoard: [{ name: "Forest", count: 99 }],
      sideBoard: [],
      commander: [{ name: "Krenko, Mob Boss", count: 1 }],
    };
    const plan: GamePlan = { rules: [{ type: "SpareMana", card: "Krenko, Mob Boss" }] };
    await savePreconDeck("Precon", precon, { type: "replace" });
    expect(loadSavedDeckPlan("Precon")).toBeNull();
    saveSavedDeckPlan(testSavedDeckTxn, "Precon", plan);

    await savePreconDeck("Precon", precon, { type: "replace" });

    expect(loadSavedDeckPlan("Precon")).toEqual(plan);

    // Another ready-made deck, which the player has saved over it.
    await savePreconDeck("Precon", precon, { type: "replace", expected: captureSavedDeck("Precon") });
    expect(loadSavedDeckPlan("Precon")).toBeNull();
  });
});
