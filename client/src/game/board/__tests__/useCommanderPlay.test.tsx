import { act, renderHook } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { GameAction, ObjectId, WaitingFor } from "../../../adapter/types.ts";
import { useGameStore } from "../../../stores/gameStore.ts";
import { useMultiplayerStore } from "../../../stores/multiplayerStore.ts";
import { usePreferencesStore } from "../../../stores/preferencesStore.ts";
import { useUiStore } from "../../../stores/uiStore.ts";
import { buildObjectMap, gameObjectFactory } from "../../../test/factories/gameObjectFactory.ts";
import {
  buildGameState,
  buildPlayers,
  buildPriorityWaitingFor,
} from "../../../test/factories/gameStateFactory.ts";
import { dispatchAction } from "../../dispatch.ts";
import { useCommanderPlay } from "../useCommanderPlay.ts";

vi.mock("../../dispatch.ts", () => ({ dispatchAction: vi.fn() }));

const YURIKO = 1;
const PARTNER = 2;
const THEIRS = 3;

const cast = (object_id: ObjectId): GameAction => ({ type: "CastSpell", data: { object_id, card_id: object_id, targets: [] } });
const ninjutsu = (creature_to_return: ObjectId): GameAction => ({
  type: "ActivateNinjutsu",
  data: { ninjutsu_object_id: YURIKO, creature_to_return },
});

function seed(legalActionsByObject: Record<string, GameAction[]>, waitingFor: WaitingFor = buildPriorityWaitingFor()) {
  useGameStore.setState({
    gameState: buildGameState({
      players: buildPlayers([0, 1]),
      objects: buildObjectMap(
        gameObjectFactory.commander().withId(YURIKO).named("Yuriko, the Tiger's Shadow").build(),
        gameObjectFactory.commander().withId(PARTNER).named("Tymna the Weaver").build(),
        gameObjectFactory.commander().withId(THEIRS).named("Omnath, Locus of Mana").ownedBy(1).build(),
      ),
      command_zone: [YURIKO, PARTNER, THEIRS],
      waiting_for: waitingFor,
    }),
    waitingFor,
    legalActionsByObject: legalActionsByObject as ReturnType<typeof useGameStore.getState>["legalActionsByObject"],
  });
}

const sent = () => vi.mocked(dispatchAction).mock.calls.map(([action]) => action);
const commanders = (playerId = 0) => renderHook(() => useCommanderPlay(playerId)).result;

describe("useCommanderPlay", () => {
  beforeEach(() => {
    useGameStore.getState().reset();
    useUiStore.setState(useUiStore.getInitialState());
    usePreferencesStore.setState({ confirmActivations: false });
    useMultiplayerStore.setState({ activePlayerId: 0, isSpectator: false });
    vi.mocked(dispatchAction).mockClear();
  });

  it("casts the commander that can be cast, and only that one", () => {
    seed({ [YURIKO]: [cast(YURIKO)] });
    const { current } = commanders();

    expect([YURIKO, PARTNER].map(current.playable)).toEqual([true, false]);
    current.play(PARTNER);
    expect(sent()).toEqual([]);
    current.play(YURIKO);
    expect(sent()).toEqual([cast(YURIKO)]);
  });

  it("uses ninjutsu, before the cast where both are offered", () => {
    seed({ [YURIKO]: [cast(YURIKO), ninjutsu(7)] });
    const { current } = commanders();

    expect(current.offer(YURIKO)).toEqual({ cast: cast(YURIKO), ninjutsu: [ninjutsu(7)] });
    current.play(YURIKO);

    expect(sent()).toEqual([ninjutsu(7)]);
  });

  it("asks which attacker comes back when there are several", () => {
    seed({ [YURIKO]: [ninjutsu(7), ninjutsu(8)] });

    commanders().current.play(YURIKO);

    expect(sent()).toEqual([]);
    expect(useUiStore.getState().pendingAbilityChoice).toEqual({
      objectId: YURIKO,
      actions: [ninjutsu(7), ninjutsu(8)],
    });
  });

  it("offers nothing while the player has no priority", () => {
    seed({ [YURIKO]: [cast(YURIKO)] });
    const result = commanders();
    expect(result.current.playable(YURIKO)).toBe(true);

    const others: WaitingFor[] = [
      buildPriorityWaitingFor({ data: { player: 1 } }),
      { type: "DeclareBlockers", data: { player: 0, valid_blocker_ids: [], valid_block_targets: {} } },
    ];
    for (const waitingFor of others) {
      act(() => seed({ [YURIKO]: [cast(YURIKO)] }, waitingFor));
      expect(result.current.playable(YURIKO)).toBe(false);
      result.current.play(YURIKO);
    }
    expect(sent()).toEqual([]);
  });

  it("knows only the commanders of the player it is asked for", () => {
    seed({ [YURIKO]: [cast(YURIKO)], [THEIRS]: [cast(THEIRS)] });

    expect([YURIKO, THEIRS].map(commanders(0).current.playable)).toEqual([true, false]);
    expect([YURIKO, THEIRS].map(commanders(1).current.playable)).toEqual([false, true]);
  });
});
