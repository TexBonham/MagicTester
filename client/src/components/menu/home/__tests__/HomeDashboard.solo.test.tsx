import { cleanup, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { MemoryRouter, Route, Routes, useLocation } from "react-router";

import type { ActiveGameMeta } from "../../../../services/gamePersistence";
import { SOLO_OPPONENT_DECK_ID } from "../../../../services/soloPractice";
import { FORMAT_DEFAULTS } from "../../../../stores/multiplayerStore";
import { HomeDashboard } from "../HomeDashboard";

const resumables = vi.hoisted(() => {
  Object.defineProperty(globalThis, "__COVERAGE_SUMMARY_URL__", {
    configurable: true,
    value: "/coverage-summary.json",
  });
  return { match: null as ActiveGameMeta | null };
});

vi.mock("../../../../hooks/useCardImage", () => ({
  useCardImage: () => ({ src: null, isLoading: false }),
}));
vi.mock("../../../../hooks/useResumables", () => ({
  useResumables: () => ({
    match: resumables.match,
    matchSummary: null,
    retainedResult: null,
    quickDraft: null,
    pod: null,
    resumeMatch: vi.fn(),
    viewRetainedResult: vi.fn(),
  }),
}));
vi.mock("../../../../stores/cardDataStore", () => ({
  useCardDataStore: (selector: (state: { status: string }) => unknown) => selector({ status: "ready" }),
}));

function SetupRouteProbe() {
  const { search } = useLocation();
  return <div data-testid="setup-route">{search}</div>;
}

function renderDashboard() {
  return render(
    <MemoryRouter>
      <Routes>
        <Route path="/" element={<HomeDashboard />} />
        <Route path="/setup" element={<SetupRouteProbe />} />
      </Routes>
    </MemoryRouter>,
  );
}

describe("HomeDashboard solo practice", () => {
  beforeEach(() => {
    localStorage.clear();
    resumables.match = null;
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue(new Response(null, { status: 404 })));
  });

  afterEach(() => {
    cleanup();
    vi.unstubAllGlobals();
  });

  it("opens the solo setup from its action tile", async () => {
    renderDashboard();

    await userEvent.click(screen.getByRole("button", { name: /Solo Practice/ }));

    expect(screen.getByTestId("setup-route")).toHaveTextContent("?solo=1");
  });

  it("labels a saved solo game on the Continue card", () => {
    resumables.match = {
      id: "solo-game",
      mode: "ai",
      difficulty: "Passive",
      formatConfig: FORMAT_DEFAULTS.Commander,
      aiSeats: [{ difficulty: "Passive", deckId: SOLO_OPPONENT_DECK_ID }],
    };

    renderDashboard();

    expect(screen.getByText("vs AI · Do nothing")).toBeInTheDocument();
  });
});
