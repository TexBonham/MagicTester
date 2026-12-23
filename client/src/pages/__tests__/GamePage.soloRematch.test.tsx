/**
 * Rematch opens a new game id, which has no stored seats: a solo game has to
 * hand its do-nothing opponents over, or the rematch deals normal AI decks.
 */
import { cleanup, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { MemoryRouter, Route, Routes, useLocation } from "react-router";
import { MotionGlobalConfig } from "framer-motion";

import { SOLO_OPPONENT_DECK_ID } from "../../services/soloPractice";
import { useGameStore } from "../../stores/gameStore";
import { gameStateFactory } from "../../test/factories/gameStateFactory";
import { setGameStoreForTest } from "../../test/helpers/gameStoreHelpers";
import { GameOverScreen } from "../GamePage";

function RematchProbe() {
  const { state } = useLocation();
  return <div data-testid="rematch-seats">{JSON.stringify(state.aiSeats ?? null)}</div>;
}

async function rematchSeats(query: string): Promise<unknown> {
  setGameStoreForTest({ gameState: gameStateFactory.withPlayers(0, 1).gameOver(0).build() });
  render(
    <MemoryRouter initialEntries={[`/over?${query}`]}>
      <Routes>
        <Route
          path="/over"
          element={<GameOverScreen winner={0} mode="ai" seatMode="ai" isOnlineMode={false} />}
        />
        <Route path="/game/:id" element={<RematchProbe />} />
      </Routes>
    </MemoryRouter>,
  );
  await userEvent.click(await screen.findByRole("button", { name: "Rematch" }));
  return JSON.parse((await screen.findByTestId("rematch-seats")).textContent ?? "");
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
    expect(await rematchSeats("mode=ai&difficulty=Passive&format=Commander&players=3")).toEqual([
      SOLO_SEAT,
      SOLO_SEAT,
    ]);
  });

  it("reads a resumed one-opponent game, whose URL names no player count", async () => {
    expect(await rematchSeats("mode=ai&difficulty=Passive")).toEqual([SOLO_SEAT]);
  });

  it("hands over no seats for a normal AI game", async () => {
    expect(await rematchSeats("mode=ai&difficulty=Medium&players=3")).toBeNull();
  });
});
