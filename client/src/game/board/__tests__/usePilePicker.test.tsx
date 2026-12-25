import { act, renderHook } from "@testing-library/react";
import type { ReactNode } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { AttackTarget, ObjectId, WaitingFor } from "../../../adapter/types.ts";
import { BoardInteractionContext } from "../../../components/board/BoardInteractionContext.tsx";
import { useGameStore } from "../../../stores/gameStore.ts";
import { useMultiplayerStore } from "../../../stores/multiplayerStore.ts";
import { useUiStore } from "../../../stores/uiStore.ts";
import { buildObjectMap, gameObjectFactory } from "../../../test/factories/gameObjectFactory.ts";
import {
  buildGameState,
  buildPlayers,
  buildPriorityWaitingFor,
  buildTargetSelectionProgress,
  targetSelectionWaitingForFactory,
} from "../../../test/factories/gameStateFactory.ts";
import { seedBlockRooms } from "../../../test/helpers/gameStoreHelpers.ts";
import { dispatchAction } from "../../dispatch.ts";
import { useBoardInteractionValue } from "../useBoardInteractionValue.ts";
import { usePilePicker, type PilePick } from "../usePilePicker.ts";

vi.mock("../../dispatch.ts", () => ({ dispatchAction: vi.fn() }));

/** Six equal creatures. Every prompt below names only 13 and 15 of them. */
const PILE = [11, 12, 13, 14, 15, 16];
const OTHER = 1;
const SOURCE = 9;

function seed(waitingFor: WaitingFor, attacked?: Record<ObjectId, AttackTarget>) {
  const gameState = buildGameState({
    players: buildPlayers([0, 1]),
    objects: buildObjectMap(
      gameObjectFactory.withId(OTHER).named("Grizzly Bears").creature(2, 2).onBattlefield().build(),
      gameObjectFactory.withId(SOURCE).named("Altar").artifact().inGraveyard().build(),
      ...PILE.map((id) => gameObjectFactory.withId(id).named("Goblin").creature(1, 1).onBattlefield().build()),
    ),
    battlefield: [OTHER, ...PILE],
    waiting_for: waitingFor,
    combat: attacked === undefined ? null : {
      attackers: Object.entries(attacked).map(([id, attack_target]) => ({
        object_id: Number(id), defending_player: 0, attack_target,
      })),
      blocker_assignments: {},
      blocker_to_attacker: {},
      blockers_declared_by: [],
      pending_blocker_declaration_events: [],
      damage_assignments: {},
      first_strike_done: false,
      damage_step_index: null,
      pending_damage: [],
      regular_damage_done: false,
    },
  });
  useGameStore.setState({ gameState, waitingFor });
}

function Board({ children }: { children: ReactNode }) {
  return (
    <BoardInteractionContext.Provider value={useBoardInteractionValue()}>{children}</BoardInteractionContext.Provider>
  );
}

const picker = (ids: readonly ObjectId[] = PILE) =>
  renderHook(() => usePilePicker(ids), { wrapper: Board }).result;

/** The pick, once it is known to ask the way the test expects. */
function asking<A extends PilePick["asks"]>(pick: PilePick | null, asks: A): Extract<PilePick, { asks: A }> {
  if (pick?.asks !== asks) throw new Error(`asks ${pick?.asks ?? "nothing"}, not ${asks}`);
  return pick as Extract<PilePick, { asks: A }>;
}

const ui = () => useUiStore.getState();
const sent = () => vi.mocked(dispatchAction).mock.calls.map(([action]) => action);

const sacrifice = (count: number, cards = [13, 15]): WaitingFor => ({
  type: "EffectZoneChoice",
  data: {
    player: 0, cards, count, source_id: SOURCE,
    effect_kind: "Sacrifice", zone: "Battlefield", destination: null,
  },
});

describe("usePilePicker", () => {
  beforeEach(() => {
    useGameStore.getState().reset();
    useUiStore.setState(useUiStore.getInitialState());
    useMultiplayerStore.setState({ activePlayerId: 0, isSpectator: false });
    vi.mocked(dispatchAction).mockClear();
  });

  it("is null while no prompt names a member", () => {
    seed(buildPriorityWaitingFor());
    const result = picker();
    expect(result.current).toBeNull();

    act(() => seed(sacrifice(1, [OTHER])));
    expect(result.current).toBeNull();
    act(() => seed(sacrifice(1)));
    expect(result.current?.eligibleIds).toEqual([13, 15]);
  });

  it("is null for an empty pile and for a prompt of another player", () => {
    seed(sacrifice(1));
    expect(picker([]).current).toBeNull();

    seed({ ...sacrifice(1), data: { ...sacrifice(1).data, player: 1 } } as WaitingFor);
    expect(picker().current).toBeNull();
  });

  describe("attackers", () => {
    beforeEach(() => {
      seed({ type: "DeclareAttackers", data: { player: 0, valid_attacker_ids: [OTHER, 13, 15] } });
      useUiStore.setState({ combatMode: "attackers", selectedAttackers: [OTHER] });
    });

    it("sends as many as asked for, the first ones, and leaves the other attackers alone", () => {
      const result = picker();
      expect(result.current).toMatchObject({ asks: "count", mode: "attackers", eligibleIds: [13, 15], picked: 0, max: 2 });

      act(() => asking(result.current, "count").commit(1));
      expect(ui().selectedAttackers).toEqual([OTHER, 13]);
      expect(result.current).toMatchObject({ picked: 1, max: 2 });

      act(() => asking(result.current, "count").commit(2));
      expect(ui().selectedAttackers).toEqual([OTHER, 13, 15]);

      act(() => asking(result.current, "count").commit(0));
      expect(ui().selectedAttackers).toEqual([OTHER]);
    });

    it("never sends more than there are, or fewer than none", () => {
      const result = picker();
      act(() => asking(result.current, "count").commit(99));
      expect(ui().selectedAttackers).toEqual([OTHER, 13, 15]);
      act(() => asking(result.current, "count").commit(-1));
      expect(ui().selectedAttackers).toEqual([OTHER]);
    });

    it("asks for a pile of two as well", () => {
      expect(picker([12, 13]).current).toMatchObject({ mode: "attackers", eligibleIds: [13], max: 1 });
    });
  });

  it("collects as many for a choice as others leave room for", () => {
    seed(sacrifice(2, [OTHER, 13, 15]));
    const result = picker();
    expect(result.current).toMatchObject({ asks: "count", mode: "boardChoice", eligibleIds: [13, 15], picked: 0, max: 2 });

    act(() => useUiStore.setState({ selectedCardIds: [OTHER] }));
    expect(result.current).toMatchObject({ picked: 0, max: 1 });
    act(() => asking(result.current, "count").commit(2));
    expect(ui().selectedCardIds).toEqual([OTHER, 13]);
    expect(result.current).toMatchObject({ picked: 1, max: 1 });
    expect(sent()).toEqual([]);
  });

  it("lets every member be picked where the choice counts power, not cards", () => {
    seed({
      type: "CrewVehicle",
      data: { player: 0, vehicle_id: SOURCE, crew_power: 1, eligible_creatures: [13, 15] },
    });
    expect(picker().current).toMatchObject({ asks: "count", mode: "boardChoice", max: 2 });
  });

  it("collects creatures tapped for a cost, up to its number", () => {
    // One of the cost's creatures is not on the battlefield, so it is no choice on the board.
    seed({
      type: "PayCost",
      data: {
        player: 0, kind: { type: "TapCreatures", mode: "Fixed" }, choices: [SOURCE, 13, 15],
        count: 2, min_count: 2, resume: { type: "Resolution" },
      },
    });
    const result = picker();
    expect(result.current).toMatchObject({ asks: "count", mode: "tap", eligibleIds: [13, 15], picked: 0, max: 2 });

    act(() => useUiStore.setState({ selectedCardIds: [SOURCE] }));
    expect(result.current).toMatchObject({ max: 1 });
    act(() => asking(result.current, "count").commit(2));
    expect(ui().selectedCardIds).toEqual([SOURCE, 13]);
  });

  it("assigns the picked blocker to as many attackers of each kind as it can block", () => {
    const player: AttackTarget = { type: "Player", data: 0 };
    seed(
      {
        type: "DeclareBlockers",
        data: {
          player: 0,
          valid_blocker_ids: [OTHER],
          valid_block_targets: { [OTHER]: [13, 14, 15] },
        },
      },
      { 13: player, 14: { type: "Planeswalker", data: SOURCE }, 15: player },
    );
    seedBlockRooms({ [OTHER]: [2, 1] });
    useUiStore.setState({ combatMode: "blockers", pendingBlocker: OTHER });
    const result = picker();

    expect(result.current).toMatchObject({ asks: "stacks", mode: "blockTargets", eligibleIds: [13, 14, 15], blockerId: OTHER });
    expect(asking(result.current, "stacks").stacks).toMatchObject([
      { ids: [13, 15], picked: 0, max: 2 },
      { ids: [14], picked: 0, max: 1 },
    ]);

    act(() => asking(result.current, "stacks").stacks[0].commit(1));
    expect([...ui().blockerAssignments.get(OTHER)!]).toEqual([13]);
    expect(asking(result.current, "stacks").stacks).toMatchObject([
      { ids: [13, 15], picked: 1, max: 2 },
      { ids: [14], picked: 0, max: 1 },
    ]);

    act(() => asking(result.current, "stacks").stacks[0].commit(0));
    expect(ui().blockerAssignments.get(OTHER)).toBeUndefined();
  });

  describe("where one member answers", () => {
    it("sends the member of a choice that takes one", () => {
      seed(sacrifice(1));
      const pick = asking(picker().current, "member");

      expect(pick).toMatchObject({ mode: "boardChoice", eligibleIds: [13, 15] });
      pick.commitOne(15);

      expect(sent()).toEqual([{ type: "SelectCards", data: { cards: [15] } }]);
    });

    it("picks the blocker", () => {
      seed({
        type: "DeclareBlockers",
        data: { player: 0, valid_blocker_ids: [13, 15], valid_block_targets: { 13: [OTHER], 15: [OTHER] } },
      });
      seedBlockRooms({ 13: [1], 15: [1] });
      const handler = vi.fn();
      useUiStore.setState({ combatMode: "blockers", combatClickHandler: handler });
      const pick = asking(picker().current, "member");

      expect(pick).toMatchObject({ mode: "blockers", eligibleIds: [13, 15] });
      pick.commitOne(15);

      expect(handler).toHaveBeenCalledExactlyOnceWith(15);
    });

    it("moves the Equipment", () => {
      seed({ type: "EquipTarget", data: { player: 0, equipment_id: SOURCE, valid_targets: [13, 15] } });
      const pick = asking(picker().current, "member");

      expect(pick).toMatchObject({ mode: "equip", eligibleIds: [13, 15] });
      pick.commitOne(15);

      expect(sent()).toEqual([{ type: "Equip", data: { equipment_id: SOURCE, target_id: 15 } }]);
    });

    it("chooses the target", () => {
      seed(targetSelectionWaitingForFactory
        .withData({ selection: buildTargetSelectionProgress({ current_legal_targets: [{ Object: 13 }, { Object: 15 }] }) })
        .forPlayer(0)
        .build());
      const pick = asking(picker().current, "member");

      expect(pick).toMatchObject({ mode: "target", eligibleIds: [13, 15] });
      pick.commitOne(15);

      expect(sent()).toEqual([{ type: "ChooseTarget", data: { target: { Object: 15 } } }]);
    });
  });
});
