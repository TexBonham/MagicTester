/** Solo practice's card check beside the real deck list, which evaluates the same decks for its own badges. */
import { cleanup, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { MemoryRouter, Route, Routes } from "react-router";

import { ACTIVE_DECK_KEY, STORAGE_KEY_PREFIX } from "../../constants/storage";
import type { UseAiDeckCatalogResult } from "../../services/aiDeckCatalog";
import { GameSetupPage } from "../GameSetupPage";

const engine = vi.hoisted(() => ({
  cardDbLoaded: true,
  warmCardDatabase: () => Promise.resolve(),
  checkDeckCompatibility: vi.fn(async (request: { main_deck: string[]; summary_only: boolean }) => {
    const unknown = request.main_deck.filter((name) => name === "Sol Rign");
    const legal = { compatible: unknown.length === 0, reasons: [] };
    return {
      standard: { compatible: false, reasons: [] },
      commander: legal,
      bo3_ready: false,
      unknown_cards: unknown,
      selected_format_compatible: legal.compatible,
      selected_format_reasons: unknown.map((name) => `Unknown cards: ${name}`),
      color_identity: [],
      color_distribution: [],
      coverage: request.summary_only ? null : { total_unique: 2, supported_unique: 2, unsupported_cards: [] },
    };
  }),
}));

vi.mock("../../components/menu/MenuParticles", () => ({ MenuParticles: () => null }));
vi.mock("../../hooks/useCardImage", () => ({
  useCardImage: () => ({ src: null, isLoading: false }),
}));
vi.mock("../../audio/useAudioContext", () => ({ useAudioContext: () => undefined }));
vi.mock("../../adapter/wasm-adapter", () => ({ getSharedAdapter: () => engine }));
vi.mock("../../services/engineRuntime", async () => ({
  ...(await vi.importActual<typeof import("../../services/engineRuntime")>(
    "../../services/engineRuntime",
  )),
  bestOfThreeCeilingForFormat: vi.fn(async () => "Bo3"),
}));
vi.mock("../../services/aiDeckCatalog", async () => {
  // Its scan evaluates decks too, in summary; it is not what this file is about.
  const scanning: UseAiDeckCatalogResult = {
    candidates: [], allCandidates: [], loading: true, error: null, requestKey: null,
  };
  return {
    ...(await vi.importActual<typeof import("../../services/aiDeckCatalog")>(
      "../../services/aiDeckCatalog",
    )),
    useAiDeckCatalog: () => scanning,
  };
});

/** An imported deck: the import saves no format with it. */
function importDeck(name: string, card: string) {
  localStorage.setItem(STORAGE_KEY_PREFIX + name, JSON.stringify({
    main: [{ name: card, count: 1 }, { name: "Mountain", count: 98 }],
    sideboard: [],
    commander: ["Krenko, Mob Boss"],
  }));
  localStorage.setItem(ACTIVE_DECK_KEY, name);
}

function renderSoloSetup() {
  render(
    <MemoryRouter initialEntries={["/setup?solo=1"]}>
      <Routes>
        <Route path="/setup" element={<GameSetupPage />} />
      </Routes>
    </MemoryRouter>,
  );
}

beforeEach(() => {
  localStorage.clear();
  engine.checkDeckCompatibility.mockClear();
  vi.stubGlobal("fetch", vi.fn(async () => new Response("{}", { status: 404 })));
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

it("evaluates the chosen deck once for the card check and the deck list together", async () => {
  importDeck("Goblins", "Goblin Guide");
  renderSoloSetup();

  expect(await screen.findByRole("button", { name: "Start Practice" })).toBeEnabled();
  // The tile's legality badge: the list has its answer as well.
  expect(await screen.findByText("CMD")).toBeInTheDocument();
  expect(engine.checkDeckCompatibility).toHaveBeenCalledOnce();
});

it("keeps a way to the deck when the list drops it for an unknown card", async () => {
  importDeck("Typo", "Sol Rign");
  renderSoloSetup();

  expect(await screen.findByText("Sol Rign")).toBeInTheDocument();
  // The one left is the card check's own: the deck's tile, with its edit button, is gone from the list.
  await waitFor(() => expect(screen.getAllByRole("button", { name: "Edit Typo" })).toHaveLength(1));
  expect(screen.getByRole("alert")).toContainElement(screen.getByRole("button", { name: "Edit Typo" }));
  expect(screen.getByRole("button", { name: "Start Practice" })).toBeDisabled();
});
