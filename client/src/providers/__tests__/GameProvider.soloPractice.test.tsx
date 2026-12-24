import "fake-indexeddb/auto";
import { cleanup, render, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { ACTIVE_DECK_KEY, RANDOM_DECK_SELECTION, STORAGE_KEY_PREFIX } from "../../constants/storage";
import { buildLegalAiDeckCatalog, type AiDeckCandidate } from "../../services/aiDeckCatalog";
import { loadActiveGame, saveGame } from "../../services/gamePersistence";
import type { SoloEvent } from "../../services/soloEvents";
import { SOLO_OPPONENT_DECK, soloDeckOf, soloEventsOf, soloOpponentSeats } from "../../services/soloPractice";
import { clearActiveGame, saveActiveGame, useGameStore } from "../../stores/gameStore";
import { buildEngineAdapterMock } from "../../test/factories/engineAdapterFactory";
import { gameStateFactory } from "../../test/factories/gameStateFactory";
import { UNDECLARED_COMBO } from "../../types/bracketEstimate";
import { GameProvider, type GameProviderProps } from "../GameProvider";

const engine = vi.hoisted(() => ({ start: vi.fn(), restore: vi.fn() }));
vi.mock("../../adapter/wasm-adapter", async (importOriginal) => ({
  ...await importOriginal<typeof import("../../adapter/wasm-adapter")>(),
  getSharedAdapter: () => buildEngineAdapterMock(undefined, { initializeGame: engine.start, restoreState: engine.restore }),
}));
vi.mock("../../services/aiDeckCatalog", async (importOriginal) => ({
  ...await importOriginal<typeof import("../../services/aiDeckCatalog")>(),
  buildLegalAiDeckCatalog: vi.fn(),
}));
vi.mock("../../audio/AudioManager", () => ({ audioManager: { setContext: vi.fn() } }));
vi.mock("../../hooks/useGameplayPreferencesSync", () => ({ useGameplayPreferencesSync: () => {} }));

const SOLO_SEATS = soloOpponentSeats(2);
const NORMAL_SEATS = [{ difficulty: "Medium", deckId: "saved:Elves" }];

const game = (props: Partial<GameProviderProps> & { gameId: string }) => (
  <GameProvider mode="ai" playerCount={3} {...props}><div /></GameProvider>
);
const solo = () => useGameStore.getState().soloPractice;
const EVENTS: SoloEvent[] = [
  { kind: "removeCommander", afterTurn: 4, card: "Path to Exile" },
  { kind: "boardWipe", afterTurn: 7, card: "Wrath of God" },
];
const EVENTS_FOR_ENGINE = [
  { after_turn: 4, card: "Path to Exile", aim: "Commander" },
  { after_turn: 7, card: "Wrath of God", aim: "BestTarget" },
];

beforeEach(() => {
  engine.start.mockReset().mockResolvedValue({ events: [] });
  engine.restore.mockReset();
});

describe("GameProvider marks the session as solo practice", () => {
  beforeEach(() => {
    clearActiveGame();
    useGameStore.getState().reset();
  });
  afterEach(() => {
    cleanup();
    clearActiveGame();
  });

  it("from the stored record of the game, and keeps it when that record is cleared at the game's end", () => {
    saveActiveGame({ id: "solo", mode: "ai", difficulty: "Passive", aiSeats: SOLO_SEATS });
    const view = render(game({ gameId: "solo" }));
    expect(solo()).toBe(true);

    clearActiveGame();
    view.rerender(game({ gameId: "solo" }));
    expect(solo()).toBe(true);
  });

  it("from the seats a rematch was launched with, which has no stored record", () => {
    render(game({ gameId: "rematch", launchAiSeats: SOLO_SEATS }));
    expect(solo()).toBe(true);
  });

  // After a reload on the result screen of a continued game, or in a tab whose record another tab's game replaced.
  it("from the difficulty in the address, when neither the record nor the launch names the seats", () => {
    render(game({ gameId: "reloaded", difficulty: "Passive" }));
    expect(solo()).toBe(true);
  });

  it("not for a normal AI game that follows it", () => {
    const view = render(game({ gameId: "solo", launchAiSeats: SOLO_SEATS }));
    view.rerender(game({ gameId: "normal", launchAiSeats: NORMAL_SEATS }));
    expect(solo()).toBe(false);
  });

  it("not for a game with no AI seats", () => {
    render(game({ gameId: "hotseat", mode: "local" }));
    expect(solo()).toBe(false);
  });
});

describe("GameProvider sends the events to the engine with the decks", () => {
  beforeEach(() => {
    vi.mocked(buildLegalAiDeckCatalog).mockReset().mockResolvedValue({
      candidates: [{
        id: "saved:Elves", name: "Elves", source: { type: "saved" },
        deck: { main: [{ name: "Forest", count: 99 }], sideboard: [], commander: ["Ezuri, Renegade Leader"] },
        coveragePct: null, archetype: null, bracket: null, declaredBracket: null, comboDeclaration: UNDECLARED_COMBO,
      }],
      allCandidates: [],
    });
    localStorage.clear();
    localStorage.setItem(`${STORAGE_KEY_PREFIX}Dogs`, JSON.stringify({
      main: [{ name: "Plains", count: 99 }], sideboard: [], commander: ["Isamaru, Hound of Konda"],
    }));
    localStorage.setItem(ACTIVE_DECK_KEY, "Dogs");
    useGameStore.getState().reset();
  });
  afterEach(cleanup);

  async function sentDecks(props: Partial<GameProviderProps> & { gameId: string }) {
    render(game(props));
    await waitFor(() => expect(engine.start).toHaveBeenCalled());
    return engine.start.mock.calls[0][0];
  }

  it("in the engine's own form, for a solo game", async () => {
    const decks = await sentDecks({ gameId: "events", launchAiSeats: SOLO_SEATS, launchSoloEvents: EVENTS });

    expect(decks.scheduled_events).toEqual(EVENTS_FOR_ENGINE);
  });

  it.each([
    ["no-events", undefined],
    ["empty-events", []],
  ])("and nothing about events without one: %s", async (gameId, launchSoloEvents) => {
    const decks = await sentDecks({ gameId, launchAiSeats: SOLO_SEATS, launchSoloEvents });

    expect(decks).not.toHaveProperty("scheduled_events");
  });

  it("and never for a normal AI game", async () => {
    const decks = await sentDecks({ gameId: "normal-events", playerCount: 2, launchAiSeats: NORMAL_SEATS, launchSoloEvents: EVENTS });

    expect(decks).not.toHaveProperty("scheduled_events");
  });
});

describe("GameProvider keeps the deck a solo game was dealt", () => {
  const deck = (commander: string, land: string) => ({ main: [{ name: land, count: 99 }], sideboard: [], commander: [commander] });
  const DOGS = deck("Isamaru, Hound of Konda", "Plains");
  const GOBLINS = deck("Krenko, Mob Boss", "Mountain");
  const ELVES = deck("Ezuri, Renegade Leader", "Forest");
  const candidate = (name: string, parsed: typeof ELVES) => ({
    id: `saved:${name}`, name, source: { type: "saved" }, deck: parsed,
    coveragePct: null, archetype: null, bracket: null, declaredBracket: 3, comboDeclaration: UNDECLARED_COMBO,
  }) as AiDeckCandidate;
  const makeActive = (name: string) => localStorage.setItem(ACTIVE_DECK_KEY, name);
  const record = (id: string) => saveActiveGame({ id, mode: "ai", difficulty: "Passive", aiSeats: SOLO_SEATS });

  beforeEach(() => {
    vi.mocked(buildLegalAiDeckCatalog).mockReset();
    localStorage.clear();
    localStorage.setItem(`${STORAGE_KEY_PREFIX}Dogs`, JSON.stringify(DOGS));
    localStorage.setItem(`${STORAGE_KEY_PREFIX}Goblins`, JSON.stringify(GOBLINS));
    useGameStore.getState().reset();
  });
  afterEach(cleanup);

  it("with the game's record, whatever deck is made active afterwards", async () => {
    record("dogs");
    makeActive("Dogs");
    render(game({ gameId: "dogs" }));
    await waitFor(() => expect(loadActiveGame()?.launchDeck).toMatchObject({ name: "Dogs", parsedDeck: DOGS }));

    makeActive("Goblins");
    expect(soloDeckOf("dogs")).toMatchObject({ name: "Dogs", parsedDeck: DOGS });
  });

  it("still knows it at the end of a continued game, when the record is gone", () => {
    saveActiveGame({
      id: "continued", mode: "ai", difficulty: "Passive", aiSeats: SOLO_SEATS,
      launchDeck: { name: "Dogs", parsedDeck: DOGS, bracket: null, combo: UNDECLARED_COMBO, presentation: {} },
    });
    makeActive("Goblins");
    render(game({ gameId: "continued" }));

    clearActiveGame();

    expect(soloDeckOf("continued")).toMatchObject({ name: "Dogs", parsedDeck: DOGS });
  });

  it("and starts such a game from its address alone, with nothing drawn from the deck catalog", async () => {
    makeActive("Dogs");
    render(game({ gameId: "reloaded", difficulty: "Passive" }));

    await waitFor(() => expect(engine.start).toHaveBeenCalled());
    const [decks, formatConfig, playerCount] = engine.start.mock.calls[0];
    expect(decks).toMatchObject({
      player: { commander: DOGS.commander },
      opponent: { commander: SOLO_OPPONENT_DECK.commander },
      ai_decks: [{ commander: SOLO_OPPONENT_DECK.commander }],
      ai_difficulties: ["Passive", "Passive"],
    });
    expect([formatConfig?.format, playerCount]).toEqual(["Commander", 3]);
    expect(buildLegalAiDeckCatalog).not.toHaveBeenCalled();
  });

  it("as the deck that was drawn, when the player asked for a random one", async () => {
    vi.mocked(buildLegalAiDeckCatalog).mockResolvedValue({ candidates: [candidate("Elves", ELVES)], allCandidates: [] });
    record("random");
    makeActive(RANDOM_DECK_SELECTION);
    render(game({ gameId: "random" }));

    await waitFor(() => expect(soloDeckOf("random")).toMatchObject({ name: "Elves", parsedDeck: ELVES, bracket: 3 }));
  });

  it("but not for a normal AI game", async () => {
    vi.mocked(buildLegalAiDeckCatalog).mockResolvedValue({ candidates: [candidate("Elves", ELVES)], allCandidates: [] });
    saveActiveGame({ id: "normal", mode: "ai", difficulty: "Medium", aiSeats: NORMAL_SEATS });
    makeActive("Dogs");
    render(game({ gameId: "normal" }));
    await waitFor(() => expect(buildLegalAiDeckCatalog).toHaveBeenCalled());
    await new Promise((resolve) => setTimeout(resolve, 50));

    expect(soloDeckOf("normal")).toBeUndefined();
    expect(loadActiveGame()).not.toHaveProperty("launchDeck");
  });
});

describe("GameProvider keeps the events a solo game was started with", () => {
  const record = (id: string, soloEvents?: SoloEvent[]) =>
    saveActiveGame({ id, mode: "ai", difficulty: "Passive", aiSeats: SOLO_SEATS, ...(soloEvents && { soloEvents }) });

  beforeEach(() => {
    localStorage.clear();
    localStorage.setItem(`${STORAGE_KEY_PREFIX}Dogs`, JSON.stringify({
      main: [{ name: "Plains", count: 99 }], sideboard: [], commander: ["Isamaru, Hound of Konda"],
    }));
    localStorage.setItem(ACTIVE_DECK_KEY, "Dogs");
    useGameStore.getState().reset();
  });
  afterEach(cleanup);

  it("with the game's record", async () => {
    record("eventful");
    render(game({ gameId: "eventful", launchSoloEvents: EVENTS }));
    await waitFor(() => expect(engine.start).toHaveBeenCalled());

    expect(loadActiveGame()).toMatchObject({ id: "eventful", soloEvents: EVENTS, launchDeck: { name: "Dogs" } });
  });

  it("still knows them at the end of a continued game, when the record is gone", () => {
    record("continued", EVENTS);
    render(game({ gameId: "continued" }));

    clearActiveGame();

    expect(soloEventsOf("continued")).toEqual(EVENTS);
  });

  it("starts with them when the page was reloaded before the game was ever saved", async () => {
    record("unsaved", EVENTS);
    render(game({ gameId: "unsaved" }));
    await waitFor(() => expect(engine.start).toHaveBeenCalled());

    expect(engine.start.mock.calls[0][0].scheduled_events).toEqual(EVENTS_FOR_ENGINE);
  });

  it("but continues a saved game with what the engine saved, and starts nothing", async () => {
    const saved = { ...gameStateFactory.withPlayers(0, 1, 2).build(), scheduled_events: ["the engine's own"] };
    await saveGame("saved", saved);
    record("saved", EVENTS);
    render(game({ gameId: "saved" }));
    await waitFor(() => expect(engine.restore).toHaveBeenCalled());

    expect(engine.restore.mock.calls[0][0]).toMatchObject({ scheduled_events: ["the engine's own"] });
    expect(engine.start).not.toHaveBeenCalled();
  });

  it("and writes nothing about events for a game without them", async () => {
    record("eventful", EVENTS);
    const view = render(game({ gameId: "eventful" }));
    record("quiet");
    view.rerender(game({ gameId: "quiet" }));
    await waitFor(() => expect(loadActiveGame()?.launchDeck).toBeDefined());

    expect(soloEventsOf("quiet")).toBeUndefined();
    expect(loadActiveGame()).not.toHaveProperty("soloEvents");
  });
});
