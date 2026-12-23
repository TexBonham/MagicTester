import "fake-indexeddb/auto";
import { act, cleanup, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MotionGlobalConfig } from "framer-motion";
import { get } from "idb-keyval";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { MemoryRouter, Route, Routes, useLocation } from "react-router";

import type { GameState } from "../../adapter/types.ts";
import { GAME_KEY_PREFIX } from "../../constants/storage.ts";
import { FORMAT_DEFAULTS, useMultiplayerStore } from "../../stores/multiplayerStore.ts";
import { loadActiveGame, loadGame, saveActiveGame, saveGame } from "../../services/gamePersistence.ts";
import { getGameStore } from "../../services/gamePersistenceStore.ts";
import { useGameStore } from "../../stores/gameStore.ts";
import { usePreferencesStore } from "../../stores/preferencesStore.ts";
import { soloOpponentSeats } from "../../services/soloPractice.ts";
import { gameStateFactory } from "../../test/factories/gameStateFactory.ts";
import { setGameStoreForTest } from "../../test/helpers/gameStoreHelpers.ts";
import { GamePage } from "../GamePage.tsx";

vi.mock("../../providers/GameProvider.tsx", () => ({
  GameProvider: ({ children }: { children: React.ReactNode }) => <>{children}</>,
}));
vi.mock("../../hooks/useIsMobile.ts", () => ({ useIsMobile: () => false }));
vi.mock("../../hooks/useIsCompactHeight.ts", () => ({ useIsCompactHeight: () => false }));
vi.mock("../../audio/useAudioContext.ts", () => ({ useAudioContext: () => undefined }));
vi.mock("../../hooks/useGameplayPreferencesSync.ts", () => ({ useGameplayPreferencesSync: () => undefined }));
vi.mock("../../hooks/useCardDataMeta.ts", () => ({ useCardDataMeta: () => null, formatRelativeDate: () => "" }));
vi.mock("../../components/board/BattlefieldBackground.tsx", () => ({ BattlefieldBackground: () => null }));
vi.mock("../../components/board/GameBoard.tsx", () => ({ GameBoard: () => null }));
vi.mock("../../components/stack/StackDisplay.tsx", () => ({ StackDisplay: () => null }));
vi.mock("../../components/chrome/GameMenu.tsx", () => ({ GameMenu: () => null }));

const QUERY = "mode=ai&difficulty=Passive&format=Commander&players=4&match=bo1";

/** The engine publishes whose turn it is only once the opening hands are settled. */
const ON_TURN_THREE = gameStateFactory
  .withPlayers(0, 1, 2, 3)
  .onTurn(3)
  .priority(0)
  .build({ format_config: FORMAT_DEFAULTS.Commander, derived: { turn: { owner: { type: "Individual", data: 0 } } } });
const CHOOSING_HANDS = gameStateFactory
  .withPlayers(0, 1, 2, 3)
  .waitingFor({
    type: "MulliganDecision",
    data: { pending: [{ player: 0, mulligan_count: 0, phase: { type: "Declare" } }], free_first_mulligan: true },
  })
  .build({ format_config: FORMAT_DEFAULTS.Commander });

/** A fresh id for each test: a game that was thrown away stays gone, whatever is saved under its id later. */
let oldGame: string;
let route: ReturnType<typeof useLocation>;
function RouteProbe() {
  route = useLocation();
  return null;
}

async function openGame(gameState: GameState, { soloPractice = true } = {}) {
  oldGame = crypto.randomUUID();
  await saveGame(oldGame, gameState);
  saveActiveGame({ id: oldGame, mode: "ai", difficulty: "Passive", aiSeats: soloOpponentSeats(3) });
  setGameStoreForTest({ gameId: oldGame, gameMode: "ai", gameState, soloPractice });
  render(
    <MemoryRouter initialEntries={[`/game/${oldGame}?${QUERY}`]}>
      <RouteProbe />
      <Routes>
        <Route path="/game/:id" element={<GamePage />} />
      </Routes>
    </MemoryRouter>,
  );
}

/** The game on screen after New shuffle: another id, and everything else as it was. */
function newGameId(): string {
  const [, id] = /^\/game\/(.+)$/.exec(route.pathname)!;
  expect(id).not.toBe(oldGame);
  return id;
}

const newShuffle = () => screen.getByRole("button", { name: "New shuffle" });

beforeEach(() => {
  MotionGlobalConfig.skipAnimations = true;
  localStorage.clear();
  sessionStorage.clear();
  act(() => {
    useMultiplayerStore.setState({ activePlayerId: 0, isSpectator: false });
    usePreferencesStore.setState({ animationSpeedMultiplier: 0, multiplayerBoardLayout: "focused" });
  });
});

afterEach(() => {
  MotionGlobalConfig.skipAnimations = false;
  cleanup();
  act(() => useGameStore.getState().reset());
});

describe("GamePage solo toolbar", () => {
  it("is not offered outside solo practice", async () => {
    await openGame(ON_TURN_THREE, { soloPractice: false });

    expect(screen.queryByRole("button", { name: "New shuffle" })).toBeNull();
    expect(screen.queryByRole("button", { name: "This card is wrong" })).toBeNull();
  });

  it("shuffles again at once, with the same deck and settings, while the opening hand is chosen", async () => {
    await openGame(CHOOSING_HANDS);
    const panel = screen.getByRole("dialog", { name: "Review your opening hand" });

    await userEvent.click(within(panel).getByRole("button", { name: "New shuffle" }));

    const id = newGameId();
    expect(route.search).toBe(`?${QUERY}`);
    expect(route.state).toEqual({
      formatConfig: CHOOSING_HANDS.format_config,
      freshAiGameId: id,
      aiSeats: soloOpponentSeats(3),
    });
  });

  it("can be pressed again and again", async () => {
    await openGame(CHOOSING_HANDS);
    const ids = new Set<string>();

    for (let press = 0; press < 3; press += 1) {
      await userEvent.click(screen.getAllByRole("button", { name: "New shuffle" })[0]);
      ids.add(newGameId());
    }

    expect(ids.size).toBe(3);
  });

  it("asks first once the game is under way", async () => {
    await openGame(ON_TURN_THREE);

    await userEvent.click(newShuffle());
    const question = screen.getByRole("alertdialog");
    expect(route.pathname).toBe(`/game/${oldGame}`);
    await userEvent.click(within(question).getByRole("button", { name: "Cancel" }));

    expect(route.pathname).toBe(`/game/${oldGame}`);
    expect(await loadGame(oldGame)).not.toBeNull();

    await userEvent.click(newShuffle());
    await userEvent.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "New shuffle" }));

    newGameId();
  });

  it("does not ask when the game has already ended", async () => {
    await openGame({ ...ON_TURN_THREE, waiting_for: { type: "GameOver", data: { winner: 0 } } });

    await userEvent.click(newShuffle());

    newGameId();
  });

  it("leaves the new game to continue from the home page, not the unfinished one", async () => {
    await openGame(CHOOSING_HANDS);

    await userEvent.click(screen.getAllByRole("button", { name: "New shuffle" })[0]);

    expect(loadActiveGame()).toEqual({
      id: newGameId(),
      mode: "ai",
      difficulty: "Passive",
      aiSeats: soloOpponentSeats(3),
      formatConfig: CHOOSING_HANDS.format_config,
    });
    // Read from the store itself: `loadGame` would finish an unfinished clean-up.
    const stored = () => get(GAME_KEY_PREFIX + oldGame, getGameStore());
    await waitFor(async () => expect(await stored()).toBeUndefined());
    // An autosave that was still on its way does not bring the old game back.
    await saveGame(oldGame, CHOOSING_HANDS);
    expect(await stored()).toBeUndefined();
  });
});
