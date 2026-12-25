import { act, cleanup, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { WaitingFor } from "../../../adapter/types.ts";
import { useGameStore } from "../../../stores/gameStore.ts";
import { useMultiplayerStore } from "../../../stores/multiplayerStore.ts";
import { gameObjectFactory } from "../../../test/factories/gameObjectFactory.ts";
import { gameStateFactory } from "../../../test/factories/gameStateFactory.ts";
import { setGameStoreForTest } from "../../../test/helpers/gameStoreHelpers.ts";
import { SeparatePilesChoiceModal } from "../SeparatePilesModal.tsx";
import { VoteChoiceModal } from "../VoteChoiceModal.tsx";

vi.mock("../../../hooks/useCardImage.ts", () => ({ useCardImage: () => ({ src: null, isLoading: false }) }));

type Data<T extends WaitingFor["type"]> = Extract<WaitingFor, { type: T }>["data"];
const PILES = {
  player: 0, pending: [], current: { subject: 1, pile_a: [10], pile_b: [] }, source_id: 99,
} as unknown as Data<"SeparatePilesChoice">;
const label = (player: number) => ({
  player, actor: { type: "Delegated", data: 0 }, options: ["friend", "foe"], option_labels: ["Friend", "Foe"],
  tallies: [0, 0], remaining_votes: 1, candidate_objects: [],
}) as unknown as Data<"VoteChoice">;

/** The table view publishes what it calls the players (`usePublishSeatNames`). */
const inTheTable = () => act(() => useMultiplayerStore.setState({ viewNames: new Map([[0, "You"], [1, "Opponent 1"]]) }));

beforeEach(() => {
  act(() => useMultiplayerStore.setState({ activePlayerId: 0, isSpectator: false, viewNames: null }));
  setGameStoreForTest({
    gameState: gameStateFactory.withPlayers(0, 1).withObjects(gameObjectFactory.creature(2, 2).named("Bear").ownedBy(1).withId(10).build()).build(),
  });
});
afterEach(() => {
  cleanup();
  act(() => {
    useGameStore.getState().reset();
    useMultiplayerStore.setState({ viewNames: null });
  });
});

describe("a prompt calls the players what the view on screen calls them", () => {
  it("where one of an opponent's piles is chosen", () => {
    render(<SeparatePilesChoiceModal data={PILES} />);
    expect(screen.getByText("Choose one of Player 2's piles.")).toBeInTheDocument();
    cleanup();

    inTheTable();
    render(<SeparatePilesChoiceModal data={PILES} />);
    expect(screen.getByText("Choose one of Opponent 1's piles.")).toBeInTheDocument();
  });

  it("where a player gets a label, also the player who gives it", () => {
    render(<VoteChoiceModal data={label(0)} />);
    expect(screen.getByText("Choose a label for Player 1")).toBeInTheDocument();
    cleanup();

    inTheTable();
    render(<VoteChoiceModal data={label(1)} />);
    expect(screen.getByText("Choose a label for Opponent 1")).toBeInTheDocument();
    cleanup();

    render(<VoteChoiceModal data={label(0)} />);
    expect(screen.getByText("Choose a label for yourself")).toBeInTheDocument();
  });
});
