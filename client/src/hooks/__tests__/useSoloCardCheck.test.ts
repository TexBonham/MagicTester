/** The real compatibility service runs here; only the engine behind it is replaced. */
import { act, cleanup, renderHook, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { RANDOM_DECK_SELECTION, STORAGE_KEY_PREFIX } from "../../constants/storage";
import { evaluateDeckCompatibility, type UnsupportedCard } from "../../services/deckCompatibility";
import type { ParsedDeck } from "../../services/deckParser";
import { useSoloCardCheck } from "../useSoloCardCheck";

const engine = vi.hoisted(() => ({ checkDeckCompatibility: vi.fn() }));
vi.mock("../../adapter/wasm-adapter", () => ({ getSharedAdapter: () => engine }));

function result(unsupportedCards: UnsupportedCard[] = [], unknownCards: string[] = []) {
  return {
    unknown_cards: unknownCards,
    coverage: { total_unique: 10, supported_unique: 10 - unsupportedCards.length, unsupported_cards: unsupportedCards },
  };
}

function unsupported(name: string, entryNames: string[] = [name]): UnsupportedCard {
  return { name, gaps: ["Effect:unknown"], entry_names: entryNames };
}

/** Each test saves its own list: the service remembers a list's result for the whole file. */
function saveDeck(name: string, deck: Partial<ParsedDeck> = {}): ParsedDeck {
  const saved: ParsedDeck = { main: [{ name: `${name} card`, count: 99 }], sideboard: [], ...deck };
  localStorage.setItem(STORAGE_KEY_PREFIX + name, JSON.stringify(saved));
  return saved;
}

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((r) => { resolve = r; });
  return { promise, resolve };
}

beforeEach(() => {
  localStorage.clear();
  engine.checkDeckCompatibility.mockReset().mockResolvedValue(result());
});

afterEach(cleanup);

describe("useSoloCardCheck", () => {
  it("has nothing to check without a deck, or before a random one is drawn", () => {
    expect(renderHook(() => useSoloCardCheck(null)).result.current).toBeNull();
    expect(renderHook(() => useSoloCardCheck(RANDOM_DECK_SELECTION)).result.current).toEqual({ status: "random" });
    expect(engine.checkDeckCompatibility).not.toHaveBeenCalled();
  });

  it("reports the engine's unknown and unsupported cards", async () => {
    saveDeck("Mixed");
    engine.checkDeckCompatibility.mockResolvedValue(result([unsupported("Planar Nexus")], ["Sol Rign"]));

    const { result: check } = renderHook(() => useSoloCardCheck("Mixed"));

    expect(check.current).toEqual({ status: "checking" });
    await waitFor(() => expect(check.current).toEqual({
      status: "checked",
      unknownCards: ["Sol Rign"],
      unsupportedCards: [unsupported("Planar Nexus")],
    }));
  });

  it("puts the commanders first and keeps the engine's order otherwise", async () => {
    saveDeck("Partners", {
      // The engine names a double-faced card by its front face and lists the deck's spelling beside it.
      commander: ["Esika, God of the Tree // The Prismatic Bridge", { name: "Tymna the Weaver" }],
    });
    engine.checkDeckCompatibility.mockResolvedValue(result([
      unsupported("Aetherflux Reservoir"),
      unsupported("Esika, God of the Tree", ["Esika, God of the Tree // The Prismatic Bridge"]),
      unsupported("Planar Nexus"),
      { name: "Tymna the Weaver", gaps: [] },
    ]));

    const { result: check } = renderHook(() => useSoloCardCheck("Partners"));

    await waitFor(() => expect(check.current?.status).toBe("checked"));
    expect(check.current).toMatchObject({
      unsupportedCards: [
        { name: "Esika, God of the Tree" },
        { name: "Tymna the Weaver" },
        { name: "Aetherflux Reservoir" },
        { name: "Planar Nexus" },
      ],
    });
  });

  it("shares the setup page's own evaluation of the deck", async () => {
    const deck = saveDeck("Shared");

    const { result: check } = renderHook(() => useSoloCardCheck("Shared"));
    await act(async () => {
      // What the deck list asks for: its legality scan, then its coverage scan.
      const options = { selectedFormat: "Commander", selectedMatchType: "Bo1" } as const;
      await evaluateDeckCompatibility(deck, { ...options, summaryOnly: true });
      await evaluateDeckCompatibility(deck, options);
    });

    expect(check.current?.status).toBe("checked");
    expect(engine.checkDeckCompatibility).toHaveBeenCalledOnce();
  });

  it.each([
    ["the engine fails", () => engine.checkDeckCompatibility.mockRejectedValue(new Error("card data missing"))],
    ["the result says nothing about support", () =>
      engine.checkDeckCompatibility.mockResolvedValue({ unknown_cards: [], coverage: null })],
  ])("reports a failed check, not a clean one, when %s", async (reason, arrange) => {
    saveDeck("Broken", { main: [{ name: reason, count: 99 }] });
    arrange();

    const { result: check } = renderHook(() => useSoloCardCheck("Broken"));

    await waitFor(() => expect(check.current).toEqual({ status: "failed" }));
  });

  it.each([
    ["damaged", () => localStorage.setItem(`${STORAGE_KEY_PREFIX}Lost`, "{")],
    ["gone", () => localStorage.removeItem(`${STORAGE_KEY_PREFIX}Lost`)],
  ])("tells a saved deck that is %s from a check that failed", async (_, arrange) => {
    arrange();

    const { result: check } = renderHook(() => useSoloCardCheck("Lost"));

    await waitFor(() => expect(check.current).toEqual({ status: "unreadable" }));
    expect(engine.checkDeckCompatibility).not.toHaveBeenCalled();
  });

  it("never answers for the previously chosen deck", async () => {
    saveDeck("First");
    saveDeck("Second");
    const second = deferred<ReturnType<typeof result>>();
    const { result: check, rerender } = renderHook(({ name }) => useSoloCardCheck(name), {
      initialProps: { name: "First" },
    });
    await waitFor(() => expect(check.current?.status).toBe("checked"));

    engine.checkDeckCompatibility.mockReturnValue(second.promise);
    rerender({ name: "Second" });
    expect(check.current).toEqual({ status: "checking" });

    await act(async () => second.resolve(result([], ["Sol Rign"])));
    expect(check.current).toMatchObject({ status: "checked", unknownCards: ["Sol Rign"] });
  });

  it("drops an answer that arrives after another deck was chosen", async () => {
    saveDeck("Slow");
    saveDeck("Fast");
    const slow = deferred<ReturnType<typeof result>>();
    engine.checkDeckCompatibility.mockReturnValueOnce(slow.promise);
    const { result: check, rerender } = renderHook(({ name }) => useSoloCardCheck(name), {
      initialProps: { name: "Slow" },
    });

    rerender({ name: "Fast" });
    await waitFor(() => expect(check.current).toMatchObject({ status: "checked", unknownCards: [] }));
    await act(async () => slow.resolve(result([], ["Sol Rign"])));

    expect(check.current).toMatchObject({ status: "checked", unknownCards: [] });
  });
});
