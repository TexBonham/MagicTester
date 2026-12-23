import type { TFunction } from "i18next";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { buildLegalAiDeckCatalog, type AiDeckCandidate } from "../../services/aiDeckCatalog";
import type { ParsedDeck } from "../../services/deckParser";
import type { LocalAiSeatPlan } from "../../services/localAiSeatPlan";
import { SOLO_OPPONENT_DECK_ID } from "../../services/soloPractice";
import { FORMAT_DEFAULTS } from "../../stores/multiplayerStore";
import { usePreferencesStore } from "../../stores/preferencesStore";
import { UNDECLARED_COMBO } from "../../types/bracketEstimate";
import { buildLocalAiDeckList } from "../GameProvider";

vi.mock("../../services/aiDeckCatalog", async (importOriginal) => ({
  ...await importOriginal<typeof import("../../services/aiDeckCatalog")>(),
  buildLegalAiDeckCatalog: vi.fn(),
}));
vi.mock("../../adapter/wasm-adapter", () => ({
  getSharedAdapter: () => ({
    getCardFaceData: async () => null,
    checkDeckPrintingsBounds: async () => {},
  }),
}));

const buildCatalog = vi.mocked(buildLegalAiDeckCatalog);
const t = ((key: string) => key) as unknown as TFunction<["game", "multiplayer"]>;
const SOLO_SEAT: LocalAiSeatPlan = { difficulty: "Passive", deckId: SOLO_OPPONENT_DECK_ID };
const myDeck: ParsedDeck = {
  main: [{ count: 99, name: "Mountain" }],
  sideboard: [],
  commander: ["Krenko, Mob Boss"],
};
const catalogDeck: AiDeckCandidate = {
  id: "saved:Elves",
  name: "Elves",
  source: { type: "saved" },
  deck: { main: [{ count: 99, name: "Forest" }], sideboard: [], commander: ["Ezuri, Renegade Leader"] },
  coveragePct: null,
  archetype: null,
  bracket: null,
  declaredBracket: null,
  comboDeclaration: UNDECLARED_COMBO,
};

function buildList(deck: ParsedDeck | null, seats: LocalAiSeatPlan[]) {
  return buildLocalAiDeckList(
    t,
    deck,
    seats.length + 1,
    FORMAT_DEFAULTS.Commander,
    "Bo1",
    null,
    UNDECLARED_COMBO,
    { type: "Default" },
    seats,
  );
}

function expectDoNothingDeck(seat: { main_deck: string[]; commander: string[] }) {
  expect(seat.commander).toEqual(["Kenrith, the Returned King"]);
  expect(seat.main_deck).toHaveLength(99);
  expect(new Set(seat.main_deck)).toEqual(new Set(["Plains", "Island", "Swamp", "Mountain", "Forest"]));
}

describe("buildLocalAiDeckList for solo practice", () => {
  beforeEach(() => {
    buildCatalog.mockReset();
    buildCatalog.mockResolvedValue({ candidates: [], allCandidates: [] });
    usePreferencesStore.setState({ artChain: [], artOverrides: {} });
  });

  it("gives every opponent the built-in deck without building the deck catalog", async () => {
    const list = await buildList(myDeck, [SOLO_SEAT, SOLO_SEAT, SOLO_SEAT]);

    expect(buildCatalog).not.toHaveBeenCalled();
    expect(list.player.commander).toEqual(["Krenko, Mob Boss"]);
    expect(list.ai_decks).toHaveLength(2);
    [list.opponent, ...list.ai_decks].forEach(expectDoNothingDeck);
    expect(list.ai_difficulties).toEqual(["Passive", "Passive", "Passive"]);
  });

  it("draws the player's own random deck from the catalog", async () => {
    buildCatalog.mockResolvedValue({ candidates: [catalogDeck], allCandidates: [catalogDeck] });

    const list = await buildList(null, [SOLO_SEAT]);

    expect(buildCatalog).toHaveBeenCalledOnce();
    expect(list.player.commander).toEqual(["Ezuri, Renegade Leader"]);
    expectDoNothingDeck(list.opponent);
    expect(list.ai_decks).toEqual([]);
  });

  it("says so when the player's random deck has nothing to draw from", async () => {
    await expect(buildList(null, [SOLO_SEAT])).rejects.toThrow("gameProvider.noLegalAiDecks.withFormat");
  });

  it("keeps the other seats on the catalog at a mixed table", async () => {
    buildCatalog.mockResolvedValue({ candidates: [catalogDeck], allCandidates: [catalogDeck] });

    const list = await buildList(myDeck, [
      SOLO_SEAT,
      { difficulty: "Medium", deckId: catalogDeck.id },
      SOLO_SEAT,
    ]);

    expectDoNothingDeck(list.opponent);
    expect(list.ai_decks[0].commander).toEqual(["Ezuri, Renegade Leader"]);
    expectDoNothingDeck(list.ai_decks[1]);
    expect(list.ai_difficulties).toEqual(["Passive", "Medium", "Passive"]);
  });
});
