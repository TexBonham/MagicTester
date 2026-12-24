/**
 * GameSetupPage — solo practice (`/setup?solo=1`): the page fixes the format to
 * Commander, swaps the opponent settings for the solo panel, and leaves the
 * remembered choices of the standard setup alone.
 */
import { act, cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { Link, MemoryRouter, Route, Routes, useLocation } from "react-router";

import type { AiDeckCandidate, UseAiDeckCatalogResult } from "../../services/aiDeckCatalog";
import type { DeckCompatibilityResult } from "../../services/deckCompatibility";
import { ACTIVE_DECK_KEY, RANDOM_DECK_SELECTION, STORAGE_KEY_PREFIX } from "../../constants/storage";
import type { ParsedDeck } from "../../services/deckParser";
import { loadActiveGame } from "../../services/gamePersistence";
import { SOLO_OPPONENT_DECK_ID } from "../../services/soloPractice";
import { usePreferencesStore } from "../../stores/preferencesStore";
import { GameSetupPage } from "../GameSetupPage";

const deckPicker = vi.hoisted(() => ({
  props: null as null | {
    selectedFormat?: string;
    selectedMatchType?: string;
    onSelectDeck?: (name: string) => void;
    onActiveDeckCompatChange?: (compat: DeckCompatibilityResult | null) => void;
  },
}));

/** Knows every card but "Sol Rign", and cannot play "Planar Nexus" properly. */
const engine = vi.hoisted(() => ({
  checkDeckCompatibility: async ({ main_deck }: { main_deck: string[] }) => ({
    unknown_cards: main_deck.filter((name) => name === "Sol Rign"),
    coverage: {
      total_unique: 2,
      supported_unique: main_deck.includes("Planar Nexus") ? 1 : 2,
      unsupported_cards: main_deck.filter((name) => name === "Planar Nexus").map((name) => ({
        name,
        gaps: ["Static:type"],
        gap_details: [{ handler: "Static:type", source_text: "This land is every nonbasic land type." }],
      })),
    },
  }),
  query: async () => "Ready",
}));
// One object per test: the page derives state from its identity.
const aiCatalog = vi.hoisted(() => ({ result: {} as Partial<UseAiDeckCatalogResult> }));

vi.mock("../../components/menu/MenuParticles", () => ({ MenuParticles: () => null }));
vi.mock("../../hooks/useCardImage", () => ({
  useCardImage: () => ({ src: null, isLoading: false }),
}));
vi.mock("../../audio/useAudioContext", () => ({ useAudioContext: () => undefined }));
vi.mock("../../adapter/wasm-adapter", () => ({
  getSharedAdapter: () => ({ warmCardDatabase: () => Promise.resolve(), ...engine }),
}));
vi.mock("../../components/menu/MyDecks", async () => ({
  ...(await vi.importActual<typeof import("../../components/menu/MyDecks")>(
    "../../components/menu/MyDecks",
  )),
  MyDecks: (props: NonNullable<typeof deckPicker.props>) => {
    deckPicker.props = props;
    return null;
  },
}));
vi.mock("../../services/engineRuntime", async () => ({
  ...(await vi.importActual<typeof import("../../services/engineRuntime")>(
    "../../services/engineRuntime",
  )),
  bestOfThreeCeilingForFormat: vi.fn(async () => "Bo3"),
}));
vi.mock("../../services/aiDeckCatalog", async () => ({
  ...(await vi.importActual<typeof import("../../services/aiDeckCatalog")>(
    "../../services/aiDeckCatalog",
  )),
  useAiDeckCatalog: () => aiCatalog.result,
}));
vi.mock("../../stores/cardDataStore", () => {
  const store = (selector: (state: { status: string }) => unknown) => selector({ status: "ready" });
  store.getState = () => ({ warm: vi.fn().mockResolvedValue(undefined) });
  return { useCardDataStore: store };
});
vi.mock("../../components/menu/AiOpponentConfig", () => ({
  AiOpponentConfig: () => <div>AI opponent settings</div>,
}));

function GameRouteProbe() {
  const { search, state } = useLocation();
  return (
    <>
      <div data-testid="game-route">{search}</div>
      <div data-testid="game-events">{JSON.stringify(state.soloEvents ?? null)}</div>
    </>
  );
}

function DeckBuilderRouteProbe() {
  const { search } = useLocation();
  return <div data-testid="deck-builder-route">{search}</div>;
}

function saveDeck(name: string, main: ParsedDeck["main"]) {
  localStorage.setItem(
    STORAGE_KEY_PREFIX + name,
    JSON.stringify({ main, sideboard: [], commander: ["Krenko, Mob Boss"] }),
  );
}

function setCatalog(candidates: Pick<AiDeckCandidate, "id" | "name">[], loading = false) {
  aiCatalog.result = {
    candidates: candidates as AiDeckCandidate[],
    allCandidates: candidates as AiDeckCandidate[],
    loading,
    error: null,
    requestKey: null,
  };
}

function renderSetup(entry: string, state?: { setupError: string }) {
  const { pathname, search } = new URL(entry, "http://localhost");
  return render(
    <MemoryRouter initialEntries={[{ pathname, search, state }]}>
      <Link to="/setup">Standard setup</Link>
      <Routes>
        <Route path="/setup" element={<GameSetupPage />} />
        <Route path="/game/:id" element={<GameRouteProbe />} />
        <Route path="/deck-builder" element={<DeckBuilderRouteProbe />} />
      </Routes>
    </MemoryRouter>,
  );
}

const REMEMBERED = {
  lastFormat: "Standard" as const,
  lastPlayerCount: 2,
  lastMatchType: "Bo3" as const,
  aiSeats: [{ difficulty: "Hard" as const, deckId: "saved:Rival" }],
};

function rememberedChoices() {
  const { lastFormat, lastPlayerCount, lastMatchType, aiSeats } = usePreferencesStore.getState();
  return { lastFormat, lastPlayerCount, lastMatchType, aiSeats };
}

beforeEach(() => {
  localStorage.clear();
  saveDeck("Goblins", [{ name: "Mountain", count: 99 }]);
  localStorage.setItem(ACTIVE_DECK_KEY, "Goblins");
  setCatalog([]);
  act(() => usePreferencesStore.setState(REMEMBERED));
});

afterEach(cleanup);

describe("GameSetupPage — solo practice", () => {
  it("replaces the opponent settings with the solo panel and fixes Commander", async () => {
    renderSetup("/setup?solo=1");

    expect(await screen.findByRole("button", { name: "Start Practice" })).toBeEnabled();
    expect(screen.getByRole("heading", { name: "Solo Practice" })).toBeInTheDocument();
    expect(screen.getByText("Goblins")).toBeInTheDocument();
    expect(screen.getByText(/40 life/)).toBeInTheDocument();
    expect(deckPicker.props).toMatchObject({ selectedFormat: "Commander", selectedMatchType: "Bo1" });
    expect(screen.queryByText("AI opponent settings")).toBeNull();
    expect(screen.queryByRole("button", { name: /Start Match/ })).toBeNull();
    expect(screen.queryByRole("button", { name: /^Format/ })).toBeNull();
  });

  it("starts the game with the picked opponents and leaves the remembered choices alone", async () => {
    const user = userEvent.setup();
    renderSetup("/setup?solo=1");

    await user.click(await screen.findByRole("radio", { name: "2" }));
    await user.click(await screen.findByRole("button", { name: "Start Practice" }));

    expect((await screen.findByTestId("game-route")).textContent).toContain(
      "difficulty=Passive&format=Commander&players=3&match=bo1",
    );
    expect(loadActiveGame()?.aiSeats?.map((seat) => seat.deckId)).toEqual([
      SOLO_OPPONENT_DECK_ID,
      SOLO_OPPONENT_DECK_ID,
    ]);
    expect(rememberedChoices()).toEqual(REMEMBERED);
  });

  it("starts the game with the events that were added", async () => {
    const user = userEvent.setup();
    renderSetup("/setup?solo=1");

    await user.click(await screen.findByRole("button", { name: "Add event" }));
    const start = screen.getByRole("button", { name: /Checking cards|Start Practice/ });
    await waitFor(() => expect(start).toBeEnabled());
    await user.click(start);

    expect(JSON.parse((await screen.findByTestId("game-events")).textContent!)).toEqual([
      { kind: "boardWipe", afterTurn: 5, card: "Wrath of God" },
    ]);
  });

  it("cannot start with no deck chosen", async () => {
    localStorage.removeItem(ACTIVE_DECK_KEY);
    renderSetup("/setup?solo=1");

    expect(await screen.findByRole("button", { name: "Start Practice" })).toBeDisabled();
  });

  it("shows the engine's reason when the deck is not legal in Commander", async () => {
    renderSetup("/setup?solo=1");
    await screen.findByRole("button", { name: "Start Practice" });

    act(() => deckPicker.props?.onActiveDeckCompatChange?.({
      selected_format_compatible: false,
      selected_format_reasons: ["Commander deck must have exactly 100 cards (found 60)"],
    } as DeckCompatibilityResult));

    expect(await screen.findByText(/exactly 100 cards/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Start Practice" })).toBeDisabled();
  });

  it("names a random deck as one, and says that it cannot be checked first", async () => {
    setCatalog([{ id: "saved:Goblins", name: "Goblins" }]);
    localStorage.setItem(ACTIVE_DECK_KEY, RANDOM_DECK_SELECTION);
    renderSetup("/setup?solo=1");

    expect(await screen.findByText("Random Deck")).toBeInTheDocument();
    expect(screen.getByText(/can't be checked first/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Start Practice" })).toBeEnabled();
  });

  it("cannot start with a random deck when no legal deck can be picked", async () => {
    localStorage.setItem(ACTIVE_DECK_KEY, RANDOM_DECK_SELECTION);
    renderSetup("/setup?solo=1");

    expect(await screen.findByText(/Add or import a deck legal in Commander/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Start Practice" })).toBeDisabled();
  });

  it("does not call the random pool empty while it is still being built", async () => {
    setCatalog([], true);
    localStorage.setItem(ACTIVE_DECK_KEY, RANDOM_DECK_SELECTION);
    renderSetup("/setup?solo=1");

    expect(await screen.findByRole("button", { name: "Start Practice" })).toBeEnabled();
    expect(screen.queryByText(/Add or import a deck/)).toBeNull();
  });

  it("starts with a deck of the player's own when no deck could be picked at random", async () => {
    renderSetup("/setup?solo=1");

    expect(await screen.findByRole("button", { name: "Start Practice" })).toBeEnabled();
    expect(screen.queryByText(/Add or import a deck/)).toBeNull();
  });

  it("lists the cards that may not work and starts anyway when told to", async () => {
    saveDeck("Nexus", [{ name: "Planar Nexus", count: 1 }, { name: "Mountain", count: 98 }]);
    localStorage.setItem(ACTIVE_DECK_KEY, "Nexus");
    renderSetup("/setup?solo=1");

    const playAnyway = await screen.findByRole("button", { name: "Play anyway" });
    expect(screen.getByText("Planar Nexus")).toBeInTheDocument();
    expect(screen.getByText("This land is every nonbasic land type.")).toBeInTheDocument();
    await userEvent.setup().click(playAnyway);

    expect(await screen.findByTestId("game-route")).toHaveTextContent("difficulty=Passive");
  });

  it("never starts with a card the engine does not know, and leads to the deck to fix it", async () => {
    saveDeck("Typo", [{ name: "Sol Rign", count: 1 }, { name: "Mountain", count: 98 }]);
    localStorage.setItem(ACTIVE_DECK_KEY, "Typo");
    renderSetup("/setup?solo=1");

    expect(await screen.findByText("Sol Rign")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Start Practice" })).toBeDisabled();
    expect(screen.queryByRole("button", { name: "Play anyway" })).toBeNull();
    await userEvent.setup().click(screen.getByRole("button", { name: "Edit Typo" }));

    const search = new URLSearchParams((await screen.findByTestId("deck-builder-route")).textContent ?? "");
    expect(search.get("deck")).toBe("Typo");
    expect(search.get("returnTo")).toBe("/setup?solo=1");
  });

  it("shows why the last solo game did not start, until another deck is chosen", async () => {
    saveDeck("Elves", [{ name: "Forest", count: 99 }]);
    renderSetup("/setup?solo=1", { setupError: "Seat 0: deck rejected" });

    expect(await screen.findByText("Seat 0: deck rejected")).toBeInTheDocument();

    act(() => deckPicker.props?.onSelectDeck?.("Elves"));

    expect(await screen.findByText("Elves")).toBeInTheDocument();
    expect(screen.queryByText("Seat 0: deck rejected")).toBeNull();
  });

  it("does not carry the reason over to the standard setup", async () => {
    renderSetup("/setup?solo=1", { setupError: "Seat 0: deck rejected" });
    expect(await screen.findByText("Seat 0: deck rejected")).toBeInTheDocument();

    await userEvent.setup().click(screen.getByRole("link", { name: "Standard setup" }));

    expect(await screen.findByText("AI opponent settings")).toBeInTheDocument();
    expect(screen.queryByText("Seat 0: deck rejected")).toBeNull();
  });

  it("restores the remembered setup when the player leaves solo practice on the same page", async () => {
    renderSetup("/setup?solo=1");
    await screen.findByRole("button", { name: "Start Practice" });

    await userEvent.setup().click(screen.getByRole("link", { name: "Standard setup" }));

    expect(await screen.findByText("AI opponent settings")).toBeInTheDocument();
    await waitFor(() =>
      expect(deckPicker.props).toMatchObject({ selectedFormat: "Standard", selectedMatchType: "Bo3" }));
  });
});

describe("GameSetupPage — without solo=1", () => {
  it("shows why the last game did not start", async () => {
    renderSetup("/setup", { setupError: "Seat 0: deck rejected" });

    expect(await screen.findByText("Seat 0: deck rejected")).toBeInTheDocument();
  });

  it("shows the standard setup in the remembered format", async () => {
    renderSetup("/setup");

    expect(await screen.findByText("AI opponent settings")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Start Match/ })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /^Format: Standard/ })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Start Practice" })).toBeNull();
    expect(deckPicker.props).toMatchObject({ selectedFormat: "Standard", selectedMatchType: "Bo3" });
    expect(rememberedChoices()).toEqual(REMEMBERED);
  });
});
