import "fake-indexeddb/auto";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { AI_DIFFICULTIES } from "../../constants/ai";
import { ACTIVE_DECK_KEY, RANDOM_DECK_SELECTION, getDeckMeta } from "../../constants/storage";
import { clearActiveGame, loadActiveGame, useGameStore } from "../../stores/gameStore";
import { FORMAT_DEFAULTS } from "../../stores/multiplayerStore";
import {
  installFifoWebLocks,
  resetSavedDeckLibraryForTests,
  uninstallWebLocks,
} from "../../test/helpers/webLocks";
import { gameStateFactory } from "../../test/factories/gameStateFactory";
import { commanderNames } from "../deckParser";
import { isPracticeGame, loadCheckpoints, loadGame, markPracticeGame, saveActiveGame, saveCheckpoints, saveGame } from "../gamePersistence";
import { launchedAiSeats, resolveLocalAiSeatPlan } from "../localAiSeatPlan";
import type { SoloEvent } from "../soloEvents";
import {
  SOLO_OPPONENT_DECK,
  SOLO_OPPONENT_DECK_ID,
  isSoloPractice,
  launchSoloPractice,
} from "../soloPractice";

const SOLO_SEAT = { difficulty: "Passive", deckId: SOLO_OPPONENT_DECK_ID };

beforeEach(async () => {
  installFifoWebLocks();
  await resetSavedDeckLibraryForTests(); // clears localStorage
  useGameStore.setState({ gameId: null });
});

afterEach(() => {
  uninstallWebLocks();
});

describe("SOLO_OPPONENT_DECK", () => {
  it("is Kenrith and 99 basic lands, so it is a legal Commander deck", () => {
    expect(commanderNames(SOLO_OPPONENT_DECK.commander)).toEqual(["Kenrith, the Returned King"]);
    expect(SOLO_OPPONENT_DECK.main).toEqual([
      { name: "Plains", count: 20 },
      { name: "Island", count: 20 },
      { name: "Swamp", count: 20 },
      { name: "Mountain", count: 20 },
      { name: "Forest", count: 19 },
    ]);
    expect(SOLO_OPPONENT_DECK.main.reduce((sum, card) => sum + card.count, 0)).toBe(99);
    expect(SOLO_OPPONENT_DECK.sideboard).toEqual([]);
  });
});

describe("launchSoloPractice", () => {
  it("opens a best-of-one Commander game with a random first player", () => {
    const navigate = vi.fn();

    launchSoloPractice(navigate, 2, []);

    const id = useGameStore.getState().gameId;
    expect(navigate).toHaveBeenCalledOnce();
    expect(navigate.mock.calls[0][0]).toBe(
      `/game/${id}?mode=ai&difficulty=Passive&format=Commander&players=3&match=bo1`,
    );
    expect(navigate.mock.calls[0][1].state).toEqual({
      formatConfig: FORMAT_DEFAULTS.Commander,
      freshAiGameId: id,
      aiSeats: [SOLO_SEAT, SOLO_SEAT],
    });
  });

  it("hands the scheduled events to the new game", () => {
    const navigate = vi.fn();
    const events: SoloEvent[] = [{ kind: "removeCommander", afterTurn: 4, card: "Path to Exile" }];

    launchSoloPractice(navigate, 1, events);

    expect(navigate.mock.calls[0][1].state.soloEvents).toEqual(events);
  });

  it("stores one do-nothing seat per opponent in the resume record", () => {
    launchSoloPractice(vi.fn(), 2, []);

    expect(loadActiveGame()).toMatchObject({
      mode: "ai",
      difficulty: "Passive",
      formatConfig: FORMAT_DEFAULTS.Commander,
    });
    expect(loadActiveGame()?.aiSeats).toEqual([SOLO_SEAT, SOLO_SEAT]);
    expect(loadActiveGame()?.first).toBeUndefined();
  });

  it("resumes with the same opponents from the stored record alone", () => {
    launchSoloPractice(vi.fn(), 3, []);
    const id = useGameStore.getState().gameId!;

    // A reload or the home page's Continue card carries no router state.
    expect(resolveLocalAiSeatPlan(id, 4)).toEqual([SOLO_SEAT, SOLO_SEAT, SOLO_SEAT]);
    expect(isSoloPractice(launchedAiSeats(id) ?? [])).toBe(true);
  });

  it("keeps the opponents from router state when the record could not be stored", () => {
    const navigate = vi.fn();
    launchSoloPractice(navigate, 1, []);
    clearActiveGame();

    const { aiSeats, freshAiGameId } = navigate.mock.calls[0][1].state;
    expect(resolveLocalAiSeatPlan(freshAiGameId, 2, aiSeats)).toEqual([SOLO_SEAT]);
  });

  describe("over a game that was left unfinished", () => {
    const board = gameStateFactory.withPlayers(0, 1).build();
    async function leaveUnfinished(id: string) {
      await saveGame(id, board);
      await saveCheckpoints(id, [board]);
      markPracticeGame(id);
    }

    it("removes that game when it was solo practice: nothing can open it any more", async () => {
      launchSoloPractice(vi.fn(), 1, []);
      const left = useGameStore.getState().gameId!;
      await leaveUnfinished(left);

      launchSoloPractice(vi.fn(), 2, []);
      const started = useGameStore.getState().gameId!;
      await saveGame(started, board);

      await vi.waitFor(async () => expect(await loadGame(left)).toBeNull());
      expect(await loadCheckpoints(left)).toEqual([]);
      expect(isPracticeGame(left)).toBe(false);
      expect(await loadGame(started)).not.toBeNull();
      expect(loadActiveGame()?.id).toBe(started);
    });

    it("leaves any other game alone", async () => {
      saveActiveGame({ id: "normal", mode: "ai", difficulty: "Medium", aiSeats: [{ difficulty: "Medium", deckId: "saved:Elves" }] });
      await leaveUnfinished("normal");

      launchSoloPractice(vi.fn(), 1, []);
      await new Promise((resolve) => setTimeout(resolve, 50));

      expect(await loadGame("normal")).not.toBeNull();
      expect(await loadCheckpoints("normal")).toHaveLength(1);
    });
  });

  it("marks the chosen deck as played", async () => {
    localStorage.setItem(ACTIVE_DECK_KEY, "My Deck");

    launchSoloPractice(vi.fn(), 1, []);

    await vi.waitFor(() => expect(getDeckMeta("My Deck")?.lastPlayedAt).toEqual(expect.any(Number)));
  });

  it("marks nothing as played for a random deck", async () => {
    localStorage.setItem(ACTIVE_DECK_KEY, RANDOM_DECK_SELECTION);

    launchSoloPractice(vi.fn(), 1, []);
    await new Promise((resolve) => setTimeout(resolve, 20));

    expect(getDeckMeta(RANDOM_DECK_SELECTION)).toBeNull();
  });
});

describe("isSoloPractice", () => {
  it("is true only when every opponent holds the do-nothing deck", () => {
    expect(isSoloPractice([{ deckId: SOLO_OPPONENT_DECK_ID }])).toBe(true);
    expect(isSoloPractice([{ deckId: SOLO_OPPONENT_DECK_ID }, { deckId: null }])).toBe(false);
    expect(isSoloPractice([{ deckId: "saved:My Deck" }])).toBe(false);
    expect(isSoloPractice([{}])).toBe(false);
    expect(isSoloPractice([])).toBe(false);
  });
});

describe("the Passive difficulty", () => {
  it("is not offered as an AI level", () => {
    expect(AI_DIFFICULTIES.map(({ id }) => id)).not.toContain("Passive");
  });
});
