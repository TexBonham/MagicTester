import { act, renderHook } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { WaitingFor } from "../../../adapter/types.ts";
import { useGameStore } from "../../../stores/gameStore.ts";
import { useMultiplayerStore } from "../../../stores/multiplayerStore.ts";
import {
  buildGameState,
  buildPlayers,
  buildTargetSelectionProgress,
  buildTargetSelectionSlot,
  targetSelectionWaitingForFactory,
} from "../../../test/factories/gameStateFactory.ts";
import { usePlayerTarget } from "../usePlayerTarget.ts";

const dispatch = vi.hoisted(() => vi.fn(async () => undefined));
vi.mock("../../../hooks/useGameDispatch.ts", () => ({ useGameDispatch: () => dispatch }));

/** The prompt "choose one of these players", asked of `forPlayer`. */
function choosePlayers(players: number[], forPlayer = 0): WaitingFor {
  const targets = players.map((player) => ({ Player: player }));
  return targetSelectionWaitingForFactory
    .withData({
      selection: buildTargetSelectionProgress({ current_legal_targets: targets }),
      target_slots: [buildTargetSelectionSlot({ legal_targets: targets })],
    })
    .forPlayer(forPlayer)
    .build();
}

describe("usePlayerTarget", () => {
  beforeEach(() => {
    dispatch.mockClear();
    useMultiplayerStore.setState({ activePlayerId: 0, isSpectator: false });
    useGameStore.setState({
      gameMode: null,
      gameState: buildGameState({ players: buildPlayers([0, 1, 2, 3]) }),
      waitingFor: null,
    });
  });

  it("chooses the player when the engine offers that player", () => {
    useGameStore.setState({ waitingFor: choosePlayers([1, 2]) });
    const { result } = renderHook(() => usePlayerTarget(2));

    result.current?.choose();

    expect(dispatch).toHaveBeenCalledExactlyOnceWith({
      type: "ChooseTarget",
      data: { target: { Player: 2 } },
    });
  });

  it("offers the player's own seat too", () => {
    useGameStore.setState({ waitingFor: choosePlayers([0]) });
    const { result } = renderHook(() => usePlayerTarget(0));

    result.current?.choose();

    expect(dispatch).toHaveBeenCalledExactlyOnceWith({
      type: "ChooseTarget",
      data: { target: { Player: 0 } },
    });
  });

  it("is null for a player the engine does not offer", () => {
    useGameStore.setState({ waitingFor: choosePlayers([1]) });
    expect(renderHook(() => usePlayerTarget(1)).result.current).not.toBeNull();
    expect(renderHook(() => usePlayerTarget(2)).result.current).toBeNull();
  });

  it("is null while another player is asked", () => {
    useGameStore.setState({ waitingFor: choosePlayers([1], 0) });
    const { result } = renderHook(() => usePlayerTarget(1));
    expect(result.current).not.toBeNull();

    act(() => useGameStore.setState({ waitingFor: choosePlayers([1], 3) }));
    expect(result.current).toBeNull();
  });

  it("is null for a spectator", () => {
    useGameStore.setState({ waitingFor: choosePlayers([1]) });
    const { result } = renderHook(() => usePlayerTarget(1));
    expect(result.current).not.toBeNull();

    act(() => useMultiplayerStore.setState({ isSpectator: true }));
    expect(result.current).toBeNull();
  });

  it("is null when nothing is asked", () => {
    useGameStore.setState({ waitingFor: choosePlayers([1]) });
    const { result } = renderHook(() => usePlayerTarget(1));
    expect(result.current).not.toBeNull();

    act(() => useGameStore.setState({ waitingFor: null }));
    expect(result.current).toBeNull();
  });
});
