import { act, cleanup, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { applyBlockClick } from "../../../game/choiceDraft";
import { dispatchAction } from "../../../game/dispatch";
import { useGameStore } from "../../../stores/gameStore";
import { useMultiplayerStore } from "../../../stores/multiplayerStore";
import { useUiStore } from "../../../stores/uiStore";
import { gameObjectFactory } from "../../../test/factories/gameObjectFactory";
import { buildTargetSelectionProgress, gameStateFactory } from "../../../test/factories/gameStateFactory";
import { seedBlockRooms, setGameStoreForTest } from "../../../test/helpers/gameStoreHelpers";
import { OpponentLines } from "../OpponentLines";
import { TableBoard } from "../TableBoard";
import { YourRows } from "../YourRows";

vi.mock("../../../game/dispatch.ts", () => ({ dispatchAction: vi.fn(async () => undefined) }));
vi.mock("../../../hooks/useCardImage.ts", () => ({ useCardImage: () => ({ src: null, isLoading: false }) }));

const OGRES = [50, 51, 52].map((id) => gameObjectFactory.creature(3, 3).named("Ogre").ownedBy(1).withId(id).build());
const WALL = gameObjectFactory.creature(0, 4).named("Wall").ownedBy(0).withId(60).build();
const PLAYERS = gameStateFactory.withPlayers(0, 1, 2).withObjects(...OGRES, WALL).activePlayer(1);

const show = () => render(
  <TableBoard>
    <OpponentLines onViewZone={vi.fn()} onOpenPiles={vi.fn()} />
    <YourRows density="full" onPiles={vi.fn()} />
  </TableBoard>,
);
const theirs = () => within(screen.getByRole("group", { name: "Opponent 1: Permanents" }));
const blocks = () => [...useUiStore.getState().blockerAssignments].map(([blocker, attackers]) => [blocker, [...attackers]]);
const ogres = () => theirs().getAllByRole("button", { name: /^Ogre,/ }).map((button) => button.getAttribute("aria-label"));

beforeEach(() => act(() => useMultiplayerStore.setState({ activePlayerId: 0, isSpectator: false })));
afterEach(() => {
  cleanup();
  vi.clearAllMocks();
  act(() => {
    useGameStore.getState().reset();
    useUiStore.setState(useUiStore.getInitialState(), true);
  });
});

describe("the cards of an opponent", () => {
  it("are chosen as a target with one click, the one of the pile that can be", async () => {
    setGameStoreForTest({
      gameState: PLAYERS.targetSelection({
        player: 0, selection: buildTargetSelectionProgress({ current_legal_targets: [{ Object: 51 }] }),
      }).build(),
      gameMode: "ai", soloPractice: true,
    });
    show();
    expect(ogres()).toEqual(["Ogre, ×3, 3/3, Can be chosen"]);

    await userEvent.click(theirs().getByRole("button", { name: /^Ogre,/ }));

    expect(vi.mocked(dispatchAction).mock.calls.map(([action]) => action))
      .toEqual([{ type: "ChooseTarget", data: { target: { Object: 51 } } }]);
  });

  it("are blocked by the picked creature, one with a click and more through the number", async () => {
    const attackers = [50, 51, 52];
    const target = { type: "Player" as const, data: 0 };
    setGameStoreForTest({
      gameState: PLAYERS.inPhase("DeclareBlockers").waitingFor({
        type: "DeclareBlockers", data: { player: 0, valid_blocker_ids: [60], valid_block_targets: { 60: attackers } },
      }).build({
        combat: { attackers: attackers.map((object_id) => ({ object_id, defending_player: 0, attack_target: target })) } as never,
        derived: {
          combat_ready: { role: "Block", creatures: [60] },
          attack_targets: Object.fromEntries(attackers.map((id) => [id, target])),
        },
      }),
      gameMode: "ai", soloPractice: true,
    });
    const offer = seedBlockRooms({ 60: [2, 1] });
    act(() => {
      useUiStore.getState().setCombatMode("blockers");
      useUiStore.getState().setCombatClickHandler((id) => applyBlockClick(offer, id));
    });
    show();

    await userEvent.click(screen.getByRole("button", { name: /^Wall,/ }));
    expect(ogres()).toEqual(["Ogre, ×3, 3/3, to you, Can be chosen"]);
    await userEvent.click(theirs().getByRole("button", { name: /^Ogre,/ }));

    expect(blocks()).toEqual([[60, [50]]]);
    expect(ogres()).toEqual(["Ogre, 3/3, to you, 1 blocker, Can be chosen", "Ogre, ×2, 3/3, to you, Can be chosen"]);

    await userEvent.click(theirs().getByRole("button", { name: "How many of Ogre?" }));
    await userEvent.click(screen.getByRole("button", { name: "One more" }));
    expect(blocks()).toEqual([[60, [50, 51]]]);
  });
});
