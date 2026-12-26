/** Bot Testing plays the game that Solo Practice would start: the same choices give the engine the same deck list. */
import "fake-indexeddb/auto";
import { cleanup, render, waitFor } from "@testing-library/react";
import type { TFunction } from "i18next";
import { afterEach, beforeEach, expect, it, vi } from "vitest";

import { ACTIVE_DECK_KEY, RANDOM_DECK_SELECTION, STORAGE_KEY_PREFIX } from "../../constants/storage";
import { buildLegalAiDeckCatalog, type AiDeckCandidate } from "../../services/aiDeckCatalog";
import type { SoloEvent } from "../../services/soloEvents";
import { SOLO_OPPONENT_DECK, launchSoloPractice, type SoloOpponentCount } from "../../services/soloPractice";
import { clearActiveGame, useGameStore } from "../../stores/gameStore";
import { buildEngineAdapterMock } from "../../test/factories/engineAdapterFactory";
import { UNDECLARED_COMBO } from "../../types/bracketEstimate";
import { GameProvider, buildSoloDeckList } from "../GameProvider";

const engine = vi.hoisted(() => ({ start: vi.fn() }));
vi.mock("../../adapter/wasm-adapter", async (importOriginal) => ({
  ...await importOriginal<typeof import("../../adapter/wasm-adapter")>(),
  getSharedAdapter: () => buildEngineAdapterMock(undefined, { initializeGame: engine.start }),
}));
vi.mock("../../services/aiDeckCatalog", async (importOriginal) => ({
  ...await importOriginal<typeof import("../../services/aiDeckCatalog")>(),
  buildLegalAiDeckCatalog: vi.fn(),
}));
vi.mock("../../audio/AudioManager", () => ({ audioManager: { setContext: vi.fn() } }));
vi.mock("../../hooks/useGameplayPreferencesSync", () => ({ useGameplayPreferencesSync: () => {} }));

const t = ((key: string) => key) as unknown as TFunction<["game", "multiplayer"]>;
const DOGS = { main: [{ name: "Plains", count: 99 }], sideboard: [], commander: ["Isamaru, Hound of Konda"] };
const ELVES = { main: [{ name: "Forest", count: 99 }], sideboard: [], commander: ["Ezuri, Renegade Leader"] };
const EVENTS: SoloEvent[] = [
  { kind: "removeCommander", afterTurn: 4, card: " Path to Exile " },
  { kind: "counterNextSpell", afterTurn: 0, card: "Counterspell" },
];

/** What the engine gets when Solo Practice is started with these choices. */
async function soloGameDeckList(opponents: SoloOpponentCount, events: SoloEvent[]) {
  const navigate = vi.fn();
  launchSoloPractice(navigate, opponents, events);
  const { freshAiGameId, formatConfig, aiSeats, soloEvents } = navigate.mock.calls[0][1].state;
  render(
    <GameProvider
      mode="ai"
      gameId={freshAiGameId}
      difficulty="Passive"
      playerCount={opponents + 1}
      matchConfig={{ match_type: "Bo1" }}
      formatConfig={formatConfig}
      launchAiSeats={aiSeats}
      launchSoloEvents={soloEvents}
      freshAiLaunch
    >
      <div />
    </GameProvider>,
  );
  await waitFor(() => expect(engine.start).toHaveBeenCalled());
  return engine.start.mock.calls[0][0];
}

beforeEach(() => {
  engine.start.mockReset().mockResolvedValue({ events: [] });
  vi.mocked(buildLegalAiDeckCatalog).mockReset().mockResolvedValue({
    candidates: [{
      id: "saved:Elves", name: "Elves", source: { type: "saved" }, deck: ELVES,
      coveragePct: null, archetype: null, bracket: null, declaredBracket: 3, comboDeclaration: UNDECLARED_COMBO,
    } as AiDeckCandidate],
    allCandidates: [],
  });
  localStorage.clear();
  localStorage.setItem(`${STORAGE_KEY_PREFIX}Dogs`, JSON.stringify(DOGS));
  localStorage.setItem(ACTIVE_DECK_KEY, "Dogs");
  clearActiveGame();
  useGameStore.getState().reset();
});
afterEach(cleanup);

it.each([
  ["one opponent, no events", 1, []],
  ["three opponents and events", 3, EVENTS],
] as [string, SoloOpponentCount, SoloEvent[]][])("is the list of a solo game: %s", async (_, opponents, events) => {
  const { deckName, deckList } = await buildSoloDeckList(t, "Dogs", opponents, events);

  expect(deckName).toBe("Dogs");
  expect(deckList).toEqual(await soloGameDeckList(opponents, events));
  expect(deckList.player.commander).toEqual(DOGS.commander);
  expect([deckList.opponent, ...deckList.ai_decks].map((seat) => seat.commander))
    .toEqual(Array.from({ length: opponents }, () => SOLO_OPPONENT_DECK.commander));
  expect(deckList.ai_difficulties).toEqual(Array.from({ length: opponents }, () => "Passive"));
});

it("carries the events in the engine's own form", async () => {
  const { deckList } = await buildSoloDeckList(t, "Dogs", 1, EVENTS);

  expect(deckList.scheduled_events).toEqual([
    { after_turn: 4, card: "Path to Exile", aim: "Commander" },
    { after_turn: 0, card: "Counterspell", aim: "BestTarget", timing: "InResponse" },
  ]);
});

it("names the deck that was drawn for a random one", async () => {
  const { deckName, deckList } = await buildSoloDeckList(t, RANDOM_DECK_SELECTION, 1, []);

  expect(deckName).toBe("Elves");
  expect(deckList.player.commander).toEqual(ELVES.commander);
});

it("takes the deck that is asked for, whichever is active", async () => {
  localStorage.setItem(`${STORAGE_KEY_PREFIX}Elves`, JSON.stringify(ELVES));
  localStorage.setItem(ACTIVE_DECK_KEY, "Elves");

  const { deckName, deckList } = await buildSoloDeckList(t, "Dogs", 1, []);

  expect(deckName).toBe("Dogs");
  expect(deckList.player.commander).toEqual(DOGS.commander);
});

it("refuses a deck that is gone with the words of a solo game", async () => {
  localStorage.removeItem(`${STORAGE_KEY_PREFIX}Dogs`);

  await expect(buildSoloDeckList(t, "Dogs", 1, [])).rejects.toThrow("multiplayer:page.couldNotLoadDeck");
});
