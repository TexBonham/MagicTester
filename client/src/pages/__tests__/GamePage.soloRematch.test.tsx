/**
 * Rematch opens a new game id, which has no stored seats: a solo game has to
 * hand its do-nothing opponents over, or the rematch deals normal AI decks.
 * The same goes for its events, which would not come again.
 */
import { cleanup, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { MemoryRouter, Route, Routes, useLocation } from "react-router";
import { MotionGlobalConfig } from "framer-motion";

import { saveSoloEvents, type SoloEvent } from "../../services/soloEvents";
import { SOLO_OPPONENT_DECK_ID, keepSoloEvents, soloOpponentSeats } from "../../services/soloPractice";
import { clearActiveGame, saveActiveGame, useGameStore } from "../../stores/gameStore";
import { gameStateFactory } from "../../test/factories/gameStateFactory";
import { setGameStoreForTest } from "../../test/helpers/gameStoreHelpers";
import { GameOverScreen } from "../GamePage";

function RematchProbe() {
  const { state } = useLocation();
  return <div data-testid="rematch">{JSON.stringify(state)}</div>;
}

async function rematch(query: string, gameId = "over"): Promise<Record<string, unknown>> {
  setGameStoreForTest({ gameState: gameStateFactory.withPlayers(0, 1).gameOver(0).build() });
  render(
    <MemoryRouter initialEntries={[`/over/${gameId}?${query}`]}>
      <Routes>
        <Route
          path="/over/:id"
          element={<GameOverScreen winner={0} mode="ai" seatMode="ai" isOnlineMode={false} />}
        />
        <Route path="/game/:id" element={<RematchProbe />} />
      </Routes>
    </MemoryRouter>,
  );
  await userEvent.click(await screen.findByRole("button", { name: "Rematch" }));
  return JSON.parse((await screen.findByTestId("rematch")).textContent!);
}

describe("GameOverScreen — rematch of a solo game", () => {
  beforeEach(() => {
    MotionGlobalConfig.skipAnimations = true;
  });

  afterEach(() => {
    MotionGlobalConfig.skipAnimations = false;
    cleanup();
    useGameStore.getState().reset();
  });

  const SOLO_SEAT = { difficulty: "Passive", deckId: SOLO_OPPONENT_DECK_ID };

  it("keeps the same number of do-nothing opponents", async () => {
    const { aiSeats } = await rematch("mode=ai&difficulty=Passive&format=Commander&players=3");
    expect(aiSeats).toEqual([SOLO_SEAT, SOLO_SEAT]);
  });

  it("reads a resumed one-opponent game, whose URL names no player count", async () => {
    expect((await rematch("mode=ai&difficulty=Passive")).aiSeats).toEqual([SOLO_SEAT]);
  });

  it("hands over no seats for a normal AI game", async () => {
    expect(await rematch("mode=ai&difficulty=Medium&players=3")).not.toHaveProperty("aiSeats");
  });

  it("keeps the events of the game, whose record was cleared when it ended, whatever the setup page lists by now", async () => {
    const events: SoloEvent[] = [{ kind: "removeCommander", afterTurn: 4, card: "Path to Exile" }];
    saveActiveGame({ id: "eventful", mode: "ai", difficulty: "Passive", aiSeats: soloOpponentSeats(1) });
    keepSoloEvents("eventful", events);
    clearActiveGame();
    saveSoloEvents([{ kind: "boardWipe", afterTurn: 2, card: "Wrath of God" }]);

    expect((await rematch("mode=ai&difficulty=Passive", "eventful")).soloEvents).toEqual(events);
  });

  it("has no events after a game without them, though the game before had some", async () => {
    keepSoloEvents("before", [{ kind: "boardWipe", afterTurn: 7, card: "Wrath of God" }]);

    expect(await rematch("mode=ai&difficulty=Passive", "quiet")).not.toHaveProperty("soloEvents");
  });
});
