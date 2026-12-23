import { cleanup, render } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { soloOpponentSeats } from "../../services/soloPractice";
import { clearActiveGame, saveActiveGame, useGameStore } from "../../stores/gameStore";
import { buildEngineAdapterMock } from "../../test/factories/engineAdapterFactory";
import { GameProvider, type GameProviderProps } from "../GameProvider";

vi.mock("../../adapter/wasm-adapter", async (importOriginal) => ({
  ...await importOriginal<typeof import("../../adapter/wasm-adapter")>(),
  getSharedAdapter: () => buildEngineAdapterMock(),
}));
vi.mock("../../audio/AudioManager", () => ({ audioManager: { setContext: vi.fn() } }));
vi.mock("../../hooks/useGameplayPreferencesSync", () => ({ useGameplayPreferencesSync: () => {} }));

const SOLO_SEATS = soloOpponentSeats(2);
const NORMAL_SEATS = [{ difficulty: "Medium", deckId: "saved:Elves" }];

const game = (props: Partial<GameProviderProps> & { gameId: string }) => (
  <GameProvider mode="ai" playerCount={3} {...props}><div /></GameProvider>
);
const solo = () => useGameStore.getState().soloPractice;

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
