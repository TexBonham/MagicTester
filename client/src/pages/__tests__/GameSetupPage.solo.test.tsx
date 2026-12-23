/**
 * GameSetupPage — solo practice (`/setup?solo=1`): the page fixes the format to
 * Commander, swaps the opponent settings for the solo panel, and leaves the
 * remembered choices of the standard setup alone.
 */
import { act, cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { Link, MemoryRouter, Route, Routes, useLocation } from "react-router";

import type { DeckCompatibilityResult } from "../../services/deckCompatibility";
import { ACTIVE_DECK_KEY, RANDOM_DECK_SELECTION, STORAGE_KEY_PREFIX } from "../../constants/storage";
import { loadActiveGame } from "../../services/gamePersistence";
import { SOLO_OPPONENT_DECK_ID } from "../../services/soloPractice";
import { usePreferencesStore } from "../../stores/preferencesStore";
import { GameSetupPage } from "../GameSetupPage";

const deckPicker = vi.hoisted(() => ({
  props: null as null | {
    selectedFormat?: string;
    selectedMatchType?: string;
    onActiveDeckCompatChange?: (compat: DeckCompatibilityResult | null) => void;
  },
}));

vi.mock("../../components/menu/MenuParticles", () => ({ MenuParticles: () => null }));
vi.mock("../../hooks/useCardImage", () => ({
  useCardImage: () => ({ src: null, isLoading: false }),
}));
vi.mock("../../audio/useAudioContext", () => ({ useAudioContext: () => undefined }));
vi.mock("../../adapter/wasm-adapter", () => ({
  getSharedAdapter: () => ({ warmCardDatabase: () => Promise.resolve() }),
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
vi.mock("../../services/aiDeckCatalog", async () => {
  const catalog = { candidates: [], allCandidates: [], loading: false, error: null, requestKey: null };
  return {
    ...(await vi.importActual<typeof import("../../services/aiDeckCatalog")>(
      "../../services/aiDeckCatalog",
    )),
    useAiDeckCatalog: () => catalog,
  };
});
vi.mock("../../stores/cardDataStore", () => {
  const store = (selector: (state: { status: string }) => unknown) => selector({ status: "ready" });
  store.getState = () => ({ warm: vi.fn().mockResolvedValue(undefined) });
  return { useCardDataStore: store };
});
vi.mock("../../components/menu/AiOpponentConfig", () => ({
  AiOpponentConfig: () => <div>AI opponent settings</div>,
}));

function GameRouteProbe() {
  const { search } = useLocation();
  return <div data-testid="game-route">{search}</div>;
}

function renderSetup(entry: string) {
  return render(
    <MemoryRouter initialEntries={[entry]}>
      <Link to="/setup">Standard setup</Link>
      <Routes>
        <Route path="/setup" element={<GameSetupPage />} />
        <Route path="/game/:id" element={<GameRouteProbe />} />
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
  localStorage.setItem(
    STORAGE_KEY_PREFIX + "Goblins",
    JSON.stringify({ main: [{ name: "Mountain", count: 99 }], sideboard: [], commander: ["Krenko, Mob Boss"] }),
  );
  localStorage.setItem(ACTIVE_DECK_KEY, "Goblins");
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
    await user.click(screen.getByRole("button", { name: "Start Practice" }));

    expect((await screen.findByTestId("game-route")).textContent).toContain(
      "difficulty=Passive&format=Commander&players=3&match=bo1",
    );
    expect(loadActiveGame()?.aiSeats?.map((seat) => seat.deckId)).toEqual([
      SOLO_OPPONENT_DECK_ID,
      SOLO_OPPONENT_DECK_ID,
    ]);
    expect(rememberedChoices()).toEqual(REMEMBERED);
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

  it("names a random deck as one", async () => {
    localStorage.setItem(ACTIVE_DECK_KEY, RANDOM_DECK_SELECTION);
    renderSetup("/setup?solo=1");

    expect(await screen.findByText("Random Deck")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Start Practice" })).toBeEnabled();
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
