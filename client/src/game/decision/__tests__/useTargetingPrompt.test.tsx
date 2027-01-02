import { act, cleanup, render, renderHook } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { GameState, WaitingFor } from "../../../adapter/types.ts";
import { useGameStore } from "../../../stores/gameStore.ts";
import { useMultiplayerStore } from "../../../stores/multiplayerStore.ts";
import { useUiStore } from "../../../stores/uiStore.ts";
import { buildGameObjectWithCoreTypes, buildObjectMap } from "../../../test/factories/gameObjectFactory.ts";
import {
  buildGameState,
  buildPendingCast,
  buildTargetSelectionProgress,
  buildTargetSelectionSlot,
  buildTargetSelectionWaitingFor,
  buildTriggerTargetSelectionWaitingFor,
  payCostWaitingForFactory,
} from "../../../test/factories/gameStateFactory.ts";
import { useTargetingPrompt, type TargetingPrompt } from "../useTargetingPrompt.ts";

const dispatch = vi.hoisted(() => vi.fn(async () => undefined));
vi.mock("../../../hooks/useGameDispatch.ts", () => ({ useGameDispatch: () => dispatch }));

const bear = (id: number, power = 2) =>
  buildGameObjectWithCoreTypes(["Creature"], { id, name: `Bear ${id}`, power, toughness: 2, zone: "Battlefield", controller: 0 });

function ask(waitingFor: WaitingFor, extra: Partial<GameState> = {}, legalActions: { type: string }[] = []) {
  act(() => useGameStore.setState({
    gameMode: "ai",
    gameState: buildGameState({
      objects: buildObjectMap(bear(10), bear(11), bear(12), buildGameObjectWithCoreTypes(["Instant"], { id: 40, name: "Lightning Bolt", zone: "Stack" })),
      waiting_for: waitingFor,
      ...extra,
    }),
    waitingFor,
    legalActions: legalActions as never,
  }));
}

/** The prompt, which must be up. */
function shown(result: { current: TargetingPrompt | null }): TargetingPrompt {
  expect(result.current).not.toBeNull();
  return result.current!;
}

const mount = () => renderHook(() => useTargetingPrompt()).result;

beforeEach(() => {
  dispatch.mockClear();
  act(() => {
    useMultiplayerStore.setState({ playerNames: new Map(), isSpectator: false });
    useUiStore.setState({ selectedCardIds: [] });
  });
});
afterEach(cleanup);

describe("useTargetingPrompt", () => {
  it("is null while nothing is to be chosen on the board, and while another player chooses", () => {
    ask({ type: "Priority", data: { player: 0 } });
    expect(mount().current).toBeNull();
    cleanup();
    ask(buildTriggerTargetSelectionWaitingFor({
      data: {
        player: 1, target_slots: [buildTargetSelectionSlot({ legal_targets: [{ Player: 0 }] })],
        selection: buildTargetSelectionProgress(),
      },
    }));
    expect(mount().current).toBeNull();
  });

  it("offers every player who is a legal target", () => {
    ask(buildTriggerTargetSelectionWaitingFor({
      data: {
        player: 0, source_id: 10, description: "~ deals 2 damage to target player.",
        target_slots: [buildTargetSelectionSlot({ legal_targets: [{ Player: 0 }, { Player: 1 }] })],
        selection: buildTargetSelectionProgress({ current_legal_targets: [{ Player: 0 }, { Player: 1 }] }),
      },
    }), { derived: { current_target_kind: { type: "Players" } } });
    const prompt = shown(mount());

    expect(prompt.text).toBe("a player");
    expect(prompt.sentence).toBe("Choose a player");
    expect(prompt.caption).toEqual([
      { kind: "source", text: "Bear 10" },
      { kind: "description", text: "Bear 10 deals 2 damage to target player." },
    ]);
    expect(prompt.players.map(({ player, label }) => ({ player, label })))
      .toEqual([{ player: 0, label: "Choose: You" }, { player: 1, label: "Choose: Opp 2" }]);
    // A trigger can't be taken back, and its target is not optional.
    expect(prompt).toMatchObject({ cancel: null, confirm: null, skip: null, keep: [] });

    prompt.players[1].press();
    expect(dispatch).toHaveBeenCalledWith({ type: "ChooseTarget", data: { target: { Player: 1 } } });
  });

  it("lets an optional target go", () => {
    ask(buildTriggerTargetSelectionWaitingFor({
      data: {
        player: 0,
        target_slots: [buildTargetSelectionSlot({ legal_targets: [{ Object: 10 }], optional: true })],
        selection: buildTargetSelectionProgress({ current_legal_targets: [{ Object: 10 }] }),
      },
    }), { derived: { current_target_kind: { type: "Objects", data: { category: "Creature" } } } });
    const prompt = shown(mount());

    expect(prompt.text).toBe("up to one creature");
    expect(prompt.skip).toMatchObject({ label: "Skip", disabled: false });
    prompt.skip?.press();
    expect(dispatch).toHaveBeenCalledWith({ type: "ChooseTarget", data: { target: null } });
  });

  it("offers Cancel while a cast can still be taken back, and says which target it is", () => {
    const slot = buildTargetSelectionSlot({ legal_targets: [{ Object: 10 }] });
    const waitingFor = buildTargetSelectionWaitingFor({
      data: {
        player: 0, pending_cast: buildPendingCast(), target_slots: [slot, slot],
        selection: buildTargetSelectionProgress({ current_slot: 1, current_legal_targets: [{ Object: 10 }] }),
      },
    });
    ask(waitingFor, {}, [{ type: "CancelCast" }]);
    const prompt = shown(mount());

    expect(prompt.caption[0]).toEqual({ kind: "slot", text: "Target 2 of 2" });
    expect(prompt.cancel?.label).toBe("Cancel");
    prompt.cancel?.press();
    expect(dispatch).toHaveBeenCalledWith({ type: "CancelCast" });
    cleanup();

    ask(waitingFor, {}, []);
    expect(shown(mount()).cancel).toBeNull();
  });

  describe("several picks on the board", () => {
    const sacrifice = payCostWaitingForFactory.withData({
      player: 0, kind: { type: "Sacrifice" }, choices: [10, 11, 12], count: 2, min_count: 2,
    }).build();
    const pick = (...ids: number[]) => act(() => useUiStore.setState({ selectedCardIds: ids }));

    it("confirms the picked cards once there are enough", () => {
      ask(sacrifice);
      const result = mount();
      expect(shown(result).confirm).toMatchObject({ label: "Sacrifice (0/2)", disabled: true, intent: "sacrifice" });
      pick(10, 99, 12);
      expect(shown(result).confirm).toMatchObject({ label: "Sacrifice (2/2)", disabled: false });

      shown(result).confirm?.press();
      expect(dispatch).toHaveBeenCalledWith({ type: "SelectCards", data: { cards: [10, 12] } });
    });

    it("says what a tap cost may tap: creatures, or any permanents", () => {
      const tap = (choices: number[], count: number) => payCostWaitingForFactory.withData({
        player: 0, kind: { type: "TapCreatures", mode: "Fixed" }, choices, count, min_count: count,
      }).build();
      const land = buildGameObjectWithCoreTypes(["Land"], { id: 20, name: "Plains", zone: "Battlefield", controller: 0 });
      const objects = buildObjectMap(bear(10), bear(11), land);
      const text = (choices: number[], count: number) => {
        ask(tap(choices, count), { objects });
        const prompt = shown(mount());
        cleanup();
        return prompt.text;
      };

      expect(text([10, 11], 2)).toBe("Tap 2 untapped creatures");
      expect(text([10, 20], 1)).toBe("Tap 1 untapped permanent");
      expect(text([20], 1)).toBe("Tap 1 untapped permanent");
    });

    it("starts every question without picks, and keeps them when another view takes over", () => {
      ask(sacrifice);
      const Owner = () => {
        useTargetingPrompt();
        return null;
      };
      const view = render(<Owner key="classic" />);
      pick(10);
      view.rerender(<Owner key="table" />);
      expect(useUiStore.getState().selectedCardIds).toEqual([10]);

      ask({ ...sacrifice } as WaitingFor);
      expect(useUiStore.getState().selectedCardIds).toEqual([]);
      pick(11);
      view.unmount();
      expect(useUiStore.getState().selectedCardIds).toEqual([]);
    });
  });

  it("offers to keep the targets of a copy, as the engine lists it", () => {
    const keep = { label: "Remaining", action: { type: "KeepAllCopyTargets" } } as const;
    ask({
      type: "CopyRetarget",
      data: {
        player: 0, copy_id: 40, current_slot: 0,
        target_slots: [{ current: { Object: 10 }, legal_alternatives: [{ Object: 11 }] }],
      },
    } as unknown as WaitingFor, { derived: { copy_retarget_keep_controls: [keep] } });
    const prompt = shown(mount());

    expect(prompt.text).toBe("Choose new target for copy");
    expect(prompt.sentence).toBe(prompt.text);
    expect(prompt.keep).toMatchObject([{ keeps: "all", disabled: false }]);
    prompt.keep[0].press();
    expect(dispatch).toHaveBeenCalledWith({ type: "KeepAllCopyTargets" });
  });
});
