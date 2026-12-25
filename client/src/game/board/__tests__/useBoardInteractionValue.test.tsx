import { act, renderHook } from "@testing-library/react";
import { beforeEach, describe, expect, it } from "vitest";

import type { GameAction, WaitingFor } from "../../../adapter/types.ts";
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
import { useBoardInteractionValue } from "../useBoardInteractionValue.ts";

const BEAR = 1;
const FOREST = 2;
const DEER = 3;
const WALKER = 4;

function board(waitingFor: WaitingFor, overrides: Parameters<typeof buildGameState>[0] = {}) {
  const gameState = buildGameState({
    players: buildPlayers([0, 1]),
    objects: buildObjectMap(
      gameObjectFactory.withId(BEAR).named("Grizzly Bears").creature(2, 2).onBattlefield().build(),
      gameObjectFactory.withId(FOREST).named("Forest").land().onBattlefield().build(),
      gameObjectFactory.withId(DEER).named("Deer").creature(1, 1).ownedBy(1).onBattlefield().build(),
      gameObjectFactory.withId(WALKER).named("Garruk").onBattlefield().build(),
    ),
    battlefield: [BEAR, FOREST, DEER, WALKER],
    waiting_for: waitingFor,
    ...overrides,
  });
  useGameStore.setState({ gameState, waitingFor });
}

describe("useBoardInteractionValue", () => {
  beforeEach(() => {
    useGameStore.getState().reset();
    useUiStore.setState(useUiStore.getInitialState());
    useMultiplayerStore.setState({ activePlayerId: 0, isSpectator: false });
  });

  const value = () => renderHook(() => useBoardInteractionValue()).result;

  it("names what can be used and what gives mana while the player has priority", () => {
    const ability: GameAction = { type: "ActivateAbility", data: { source_id: BEAR, ability_index: 0 } };
    const mana: GameAction = {
      type: "TapLandForMana",
      data: {
        selection: {
          source: { object_id: FOREST, incarnation: 0 },
          ability_index: null,
          mana_type: "Green",
          output: { type: "Concrete", data: "Green" },
          atomic_combination: null,
          restrictions: [],
          penalty: "None",
          taps_for_mana: [],
        },
      },
    };
    board(buildPriorityWaitingFor());
    useGameStore.setState({ legalActionsByObject: { [BEAR]: [ability], [FOREST]: [mana] } });

    expect([...value().current.activatableObjectIds]).toEqual([BEAR]);
    expect([...value().current.manaTappableObjectIds]).toEqual([FOREST]);
  });

  it("names the legal targets of the player who is asked, and none for the others", () => {
    const ask = (player: number) => targetSelectionWaitingForFactory
      .withData({ selection: buildTargetSelectionProgress({ current_legal_targets: [{ Object: DEER }, { Player: 1 }] }) })
      .forPlayer(player)
      .build();
    board(ask(0));
    const result = value();
    expect([...result.current.validTargetObjectIds]).toEqual([DEER]);

    act(() => board(ask(1)));
    expect([...result.current.validTargetObjectIds]).toEqual([]);
  });

  it("names the possible attackers, those that attack, and how many attack a planeswalker", () => {
    board({ type: "DeclareAttackers", data: { player: 0, valid_attacker_ids: [BEAR] } });
    const result = value();
    expect([...result.current.validAttackerIds]).toEqual([BEAR]);

    act(() => board(buildPriorityWaitingFor(), {
      combat: {
        attackers: [
          { object_id: BEAR, defending_player: 1, attack_target: { type: "Player", data: 1 } },
          { object_id: DEER, defending_player: 0, attack_target: { type: "Planeswalker", data: WALKER } },
        ],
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
    }));
    expect([...result.current.validAttackerIds]).toEqual([]);
    expect([...result.current.committedAttackerIds]).toEqual([BEAR, DEER]);
    expect([...result.current.incomingAttackerCounts]).toEqual([[WALKER, 1]]);
  });

  it("names the attackers that can still be blocked", () => {
    board({
      type: "DeclareBlockers",
      data: { player: 0, valid_blocker_ids: [BEAR], valid_block_targets: { [BEAR]: [DEER] } },
    });
    const result = value();
    expect([...result.current.blockableAttackerIds]).toEqual([]);

    act(() => { seedBlockRooms({ [BEAR]: [1] }); });
    expect([...result.current.blockableAttackerIds]).toEqual([DEER]);
  });

  it("names the candidates of a choice on the board and the taps that can be undone", () => {
    board(
      {
        type: "EffectZoneChoice",
        data: {
          player: 0, cards: [BEAR, WALKER], count: 1, source_id: 99,
          effect_kind: "Sacrifice", zone: "Battlefield", destination: null,
        },
      },
      { derived: { undoable_mana_taps: [FOREST] } },
    );
    const result = value();
    expect([...result.current.boardChoiceObjectIds]).toEqual([BEAR, WALKER]);
    expect([...result.current.selectableSacrificeObjectIds]).toEqual([BEAR, WALKER]);
    expect([...result.current.undoableTapObjectIds]).toEqual([FOREST]);
  });

  it("names the hosts an Equipment can go to and the creatures that can be tapped for a cost", () => {
    board({ type: "EquipTarget", data: { player: 0, equipment_id: WALKER, valid_targets: [BEAR] } });
    const result = value();
    expect([...result.current.validTargetObjectIds]).toEqual([BEAR]);

    act(() => board({
      type: "PayCost",
      data: {
        player: 0, kind: { type: "TapCreatures", mode: "Fixed" }, choices: [BEAR],
        count: 1, min_count: 1, resume: { type: "Resolution" },
      },
    }));
    expect([...result.current.selectableManaCostCreatureIds]).toEqual([BEAR]);
  });

  it("has nothing to offer before there is a game", () => {
    board({ type: "DeclareAttackers", data: { player: 0, valid_attacker_ids: [BEAR] } });
    const result = value();
    expect(result.current.validAttackerIds.size).toBe(1);

    act(() => useGameStore.getState().reset());
    expect(result.current.validAttackerIds.size).toBe(0);
    expect(result.current.activatableObjectIds.size).toBe(0);
  });
});
