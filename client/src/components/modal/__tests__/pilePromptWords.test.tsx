import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import type { PilePromptDisplay, PlayerId, WaitingFor } from "../../../adapter/types.ts";
import { useGameStore } from "../../../stores/gameStore.ts";
import { useMultiplayerStore } from "../../../stores/multiplayerStore.ts";
import { buildGameObject, buildObjectMap } from "../../../test/factories/gameObjectFactory.ts";
import { buildGameState } from "../../../test/factories/gameStateFactory.ts";
import { CardChoiceModal } from "../CardChoiceModal.tsx";
import { PileOpponentModalContent } from "../PileOpponentModal.tsx";

vi.mock("../../../hooks/useGameDispatch.ts", () => ({ useGameDispatch: () => vi.fn() }));
vi.mock("../../../hooks/useCardImage.ts", () => ({
  useCardBackImage: () => ({ src: null, isLoading: false }),
  useCardImage: () => ({ src: null, isLoading: false, isRotated: false, isFlip: false }),
}));

const PILES = { pile_a: [10], pile_b: [11] };
const CREATURES_OF_P2 = { type: "Creatures", player: 1 } as const;

/** The prompt of `player`, who looks at the page. */
function show(waitingFor: WaitingFor, pile_prompt: PilePromptDisplay | undefined, player: PlayerId) {
  useMultiplayerStore.setState({ activePlayerId: player });
  const objects = buildObjectMap(
    buildGameObject({ id: 10, name: "Ox", zone: "Battlefield", controller: 1, owner: 1 }),
    buildGameObject({ id: 11, name: "Elk", zone: "Battlefield", controller: 1, owner: 1 }),
  );
  useGameStore.setState({
    gameMode: "online",
    waitingFor,
    gameState: { ...buildGameState({ objects, waiting_for: waitingFor }), derived: { pile_prompt } },
  });
  render(<CardChoiceModal />);
}

const separate = (player: PlayerId, chooser: PlayerId): WaitingFor => ({
  type: "SeparatePilesPartition",
  data: {
    player,
    eligible: [10, 11],
    remaining_subjects: [],
    completed: [],
    chooser: { kind: "Seat", player: chooser },
    source_id: 99,
  },
});

const choose = (player: PlayerId, subject: PlayerId): WaitingFor => ({
  type: "SeparatePilesChoice",
  data: { player, pending: [], current: { subject, ...PILES }, source_id: 99 },
});

afterEach(cleanup);

describe("the words of a pile prompt", () => {
  it.each([
    [{ type: "Sacrificed" }, undefined, "The chosen pile is sacrificed."],
    [{ type: "Destroyed" }, undefined, "The chosen pile is destroyed."],
    [
      { type: "Hand", player: 0 },
      { type: "Graveyard" },
      "The chosen pile goes to Player 1's hand. The other pile goes to the graveyard.",
    ],
    [
      { type: "Battlefield", player: 1 },
      { type: "LibraryBottom" },
      "The chosen pile goes onto the battlefield under your control. The other pile goes to the bottom of the library.",
    ],
  ] as const)("tells the one who chooses what happens to the pile (%o)", (chosen, other, words) => {
    show(choose(1, 1), { objects: CREATURES_OF_P2, chosen, other }, 1);
    expect(screen.getByText(`Choose one of Player 2's piles. ${words}`)).toBeInTheDocument();
  });

  it.each([
    [0, { type: "Cards" }, "Separate the cards into two piles. Player 2 will choose one."],
    [0, CREATURES_OF_P2, "Separate Player 2's creatures into two piles. Player 2 will choose one."],
    [
      0,
      { type: "Permanents", player: 1 },
      "Separate Player 2's permanents into two piles. Player 2 will choose one.",
    ],
    [1, CREATURES_OF_P2, "Separate your creatures into two piles. Player 2 will choose one."],
    [
      1,
      { type: "Permanents", player: 1 },
      "Separate your permanents into two piles. Player 2 will choose one.",
    ],
  ] as const)("names what player %i separates (%o)", (player, objects, words) => {
    show(separate(player, 1), { objects, chosen: { type: "Sacrificed" } }, player);
    expect(screen.getByText(`${words} The chosen pile is sacrificed.`)).toBeInTheDocument();
  });

  it("asks for the role that the opponent will have", () => {
    const ask = (purpose?: "Separator" | "Chooser") =>
      render(
        <PileOpponentModalContent
          waitingFor={{
            type: "SeparatePilesChooseOpponent",
            data: { player: 0, purpose, candidates: [1, 2], source_id: 99 },
          }}
          dispatch={vi.fn()}
        />,
      );
    ask("Chooser");
    expect(screen.getByText("Choose which opponent chooses one of the piles.")).toBeInTheDocument();
    cleanup();
    ask();
    expect(screen.getByText("Choose which opponent separates the cards into piles.")).toBeInTheDocument();
  });
});
