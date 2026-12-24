import "fake-indexeddb/auto";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MotionGlobalConfig } from "framer-motion";
import { useEffect } from "react";
import { get } from "idb-keyval";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { MemoryRouter, Route, Routes, useLocation } from "react-router";

import type { GameState } from "../../adapter/types.ts";
import { GAME_KEY_PREFIX } from "../../constants/storage.ts";
import { FORMAT_DEFAULTS, useMultiplayerStore } from "../../stores/multiplayerStore.ts";
import type { LaunchDeckSnapshot } from "../../services/deckSubmission.ts";
import * as persistence from "../../services/gamePersistence.ts";
import { getGameStore } from "../../services/gamePersistenceStore.ts";
import { useGameStore } from "../../stores/gameStore.ts";
import { usePreferencesStore } from "../../stores/preferencesStore.ts";
import { useUiStore } from "../../stores/uiStore.ts";
import { saveSoloEvents, type SoloEvent } from "../../services/soloEvents.ts";
import { keepSoloDeck, keepSoloEvents, soloOpponentSeats } from "../../services/soloPractice.ts";
import { useAppNotificationStore } from "../../stores/appToastStore.ts";
import { UNDECLARED_COMBO } from "../../types/bracketEstimate.ts";
import { ACTIVE_DECK_KEY, STORAGE_KEY_PREFIX } from "../../constants/storage.ts";
import { gameStateFactory } from "../../test/factories/gameStateFactory.ts";
import { setGameStoreForTest } from "../../test/helpers/gameStoreHelpers.ts";
import { GamePage } from "../GamePage.tsx";

const { loadActiveGame, loadGame, saveActiveGame, saveGame } = persistence;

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
vi.mock("../../components/chrome/GameMenu.tsx", () => ({
  GameMenu: ({ onReportCardClick }: { onReportCardClick: () => void }) => <button type="button" onClick={onReportCardClick}>Game menu: report</button>,
}));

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
/** The deck this game was dealt, and another one the player has made active since. */
const DEALT: LaunchDeckSnapshot = {
  name: "Dogs",
  parsedDeck: { main: [{ name: "Plains", count: 99 }], sideboard: [], commander: ["Isamaru, Hound of Konda"] },
  bracket: null,
  combo: UNDECLARED_COMBO,
  presentation: {},
};
const ACTIVE_NOW = { main: [{ name: "Mountain", count: 99 }], sideboard: [], commander: ["Krenko, Mob Boss"] };
/** The events a game was started with, and those the setup page lists by now. */
const EVENTS: SoloEvent[] = [
  { kind: "removeCommander", afterTurn: 4, card: "Path to Exile" },
  { kind: "boardWipe", afterTurn: 7, card: "Wrath of God" },
];
const LISTED_NOW: SoloEvent[] = [{ kind: "destroyArtifactOrEnchantment", afterTurn: 2, card: "Naturalize" }];

let route: ReturnType<typeof useLocation>;
function RouteProbe() {
  const location = useLocation();
  // After the commit: until then the page on screen, and its buttons, belong to the game before.
  useEffect(() => { route = location; }, [location]);
  return null;
}

async function openGame(gameState: GameState, { soloPractice = true } = {}) {
  oldGame = crypto.randomUUID();
  await saveGame(oldGame, gameState);
  saveActiveGame({ id: oldGame, mode: "ai", difficulty: "Passive", aiSeats: soloOpponentSeats(3) });
  keepSoloDeck(oldGame, DEALT);
  localStorage.setItem(`${STORAGE_KEY_PREFIX}Goblins`, JSON.stringify(ACTIVE_NOW));
  localStorage.setItem(ACTIVE_DECK_KEY, "Goblins");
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

const gameOnScreen = () => /^\/game\/(.+)$/.exec(route.pathname)![1];

/** The game on screen after New shuffle: it has another id. */
async function newGameId(before = oldGame): Promise<string> {
  await waitFor(() => expect(gameOnScreen()).not.toBe(before));
  return gameOnScreen();
}

/** The board's Solo menu. The opening-hand panel, which covers the board, has a button of its own. */
async function pressNewShuffle() {
  // One chip for each layout of the board; the style sheet, which no test loads, shows one of them.
  await userEvent.click(screen.getAllByRole("button", { name: "Solo" })[0]);
  await userEvent.click(screen.getByRole("menuitem", { name: "New shuffle" }));
}
const openingHand = () => screen.getByRole("dialog", { name: "Review your opening hand" });
const shuffleOpeningHand = () => userEvent.click(within(openingHand()).getByRole("button", { name: "New shuffle" }));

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
  vi.restoreAllMocks();
  useAppNotificationStore.getState().clearNotification();
  act(() => useGameStore.getState().reset());
});

describe("GamePage solo toolbar", () => {
  it("is not offered outside solo practice", async () => {
    await openGame(ON_TURN_THREE, { soloPractice: false });

    expect(screen.queryByRole("button", { name: "Solo" })).toBeNull();
  });

  // Until then nothing says that a game is under way or which format it has, so New shuffle would not ask first.
  it("is not offered while a continued game is still loading", async () => {
    await openGame(ON_TURN_THREE);
    act(() => useGameStore.setState({ gameState: null, waitingFor: null }));
    expect(screen.queryByRole("button", { name: "Solo" })).toBeNull();

    act(() => useGameStore.setState({ gameState: ON_TURN_THREE, waitingFor: ON_TURN_THREE.waiting_for }));
    await pressNewShuffle();

    expect(screen.getByRole("alertdialog")).toBeInTheDocument();
  });

  it("shuffles again at once, with the same deck and settings, while the opening hand is chosen", async () => {
    await openGame(CHOOSING_HANDS);

    await shuffleOpeningHand();

    const id = await newGameId();
    expect(route.search).toBe(`?${QUERY}`);
    expect(route.state).toEqual({
      formatConfig: CHOOSING_HANDS.format_config,
      freshAiGameId: id,
      aiSeats: soloOpponentSeats(3),
      launchDeck: DEALT,
    });
  });

  it("can be pressed again and again, and stays with the deck", async () => {
    await openGame(CHOOSING_HANDS);
    const ids = [oldGame];

    for (let press = 0; press < 3; press += 1) {
      await shuffleOpeningHand();
      ids.push(await newGameId(ids.at(-1)));
      expect(route.state.launchDeck).toEqual(DEALT);
    }

    expect(new Set(ids).size).toBe(4);
  });

  it("starts again with the events of this game, whatever the setup page lists by now", async () => {
    await openGame(CHOOSING_HANDS);
    keepSoloEvents(oldGame, EVENTS);
    saveSoloEvents(LISTED_NOW);
    const ids = [oldGame];

    for (let press = 0; press < 2; press += 1) {
      await shuffleOpeningHand();
      ids.push(await newGameId(ids.at(-1)));
      expect(route.state.soloEvents).toEqual(EVENTS);
      expect(loadActiveGame()).toMatchObject({ id: ids.at(-1), soloEvents: EVENTS, launchDeck: DEALT });
    }
  });

  it("gives a game without events none, whatever the setup page lists by now", async () => {
    await openGame(CHOOSING_HANDS);
    saveSoloEvents(LISTED_NOW);

    await shuffleOpeningHand();

    await newGameId();
    expect(route.state).not.toHaveProperty("soloEvents");
    expect(loadActiveGame()).not.toHaveProperty("soloEvents");
  });

  it("asks first once the game is under way", async () => {
    await openGame(ON_TURN_THREE);

    await pressNewShuffle();
    await userEvent.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Cancel" }));
    expect(gameOnScreen()).toBe(oldGame);
    expect(await loadGame(oldGame)).not.toBeNull();

    await pressNewShuffle();
    await userEvent.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "New shuffle" }));

    await newGameId();
  });

  it("does not ask when the game has already ended", async () => {
    await openGame({ ...ON_TURN_THREE, waiting_for: { type: "GameOver", data: { winner: 0 } } });

    await pressNewShuffle();

    await newGameId();
  });

  it("stays in the game and says so when the old game cannot be cleared", async () => {
    vi.spyOn(console, "error").mockImplementation(() => {});
    await openGame(CHOOSING_HANDS);
    vi.spyOn(IDBObjectStore.prototype, "delete").mockImplementation(() => {
      throw new DOMException("", "UnknownError");
    });

    await shuffleOpeningHand();

    await waitFor(() => expect(useAppNotificationStore.getState().notification?.title)
      .toBe("The old game couldn't be cleared, so no new one was started. Press New shuffle again."));
    expect(gameOnScreen()).toBe(oldGame);
  });

  it("leaves the new game to continue from the home page, not the unfinished one", async () => {
    await openGame(CHOOSING_HANDS);

    await shuffleOpeningHand();

    const id = await newGameId();
    expect(loadActiveGame()).toEqual({
      id,
      mode: "ai",
      difficulty: "Passive",
      aiSeats: soloOpponentSeats(3),
      formatConfig: CHOOSING_HANDS.format_config,
      launchDeck: DEALT,
    });
    // Read from the store itself: `loadGame` would finish an unfinished clean-up.
    const stored = () => get(GAME_KEY_PREFIX + oldGame, getGameStore());
    expect(await stored()).toBeUndefined();
    // An autosave that was still on its way does not bring the old game back.
    await saveGame(oldGame, CHOOSING_HANDS);
    expect(await stored()).toBeUndefined();
  });
});

// Every way to report a card that the board offers. Those that send a report to the project have nobody to send it to here.
describe("GamePage card reports", () => {
  const press = (name: string) => () => userEvent.click(screen.getByRole("button", { name }));
  const WAYS: [string, () => Promise<unknown>][] = [
    ["the flag in the game menu", press("Game menu: report")],
    ["the board's own menu", async () => {
      fireEvent.contextMenu(document.querySelector("[data-game-board-column]")!);
      await userEvent.click(await screen.findByText("Report a card problem"));
    }],
    ["the debug panel", async () => {
      act(() => useUiStore.getState().toggleDebugPanel());
      await press("Report a Card")();
    }],
    ["the first-run hint", async () => {
      act(() => usePreferencesStore.setState({
        dismissedFlowHelpNudge: true, dismissedSandboxToolsNudge: true, dismissedReportCardNudge: false,
      }));
      await press("Report a Card")();
    }],
  ];
  const wrongCard = () => screen.queryByRole("dialog", { name: "This card is wrong" });
  const picker = () => screen.queryByRole("dialog", { name: "Report a card problem" });

  beforeEach(() => act(() => usePreferencesStore.setState({ dismissedReportCardNudge: true })));
  afterEach(() => act(() => useUiStore.setState({ debugPanelOpen: false, cardReportDialogOpen: false, wrongCardDialogOpen: false })));

  it.each(WAYS)("solo practice keeps a report from %s on this computer", async (_way, report) => {
    await openGame(ON_TURN_THREE);
    await report();

    expect(wrongCard()).toBeInTheDocument();
    expect(picker()).toBeNull();
  });

  it.each(WAYS)("every other game opens the picker from %s", async (_way, report) => {
    await openGame(ON_TURN_THREE, { soloPractice: false });
    await report();

    expect(picker()).toBeInTheDocument();
    expect(wrongCard()).toBeNull();
  });

  it("the first-run hint names the Solo menu, and leaves while the dialog is open", async () => {
    await openGame(ON_TURN_THREE);
    act(() => usePreferencesStore.setState({
      dismissedFlowHelpNudge: true, dismissedSandboxToolsNudge: true, dismissedReportCardNudge: false,
    }));
    const hint = () => document.querySelector("[data-rail-nudge=report]");
    expect(hint()).toHaveTextContent("Does a card work wrongly? Choose This card is wrong in the Solo menu. It saves the card and the game on this device.");

    act(() => useUiStore.getState().openWrongCardDialog());

    expect(hint()).toBeNull();
  });
});
