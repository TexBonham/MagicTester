import { act, renderHook } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { GameAction, GameObject, ObjectAction, ObjectId } from "../../../adapter/types.ts";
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
import { dispatchAction, dispatchActionWithOutcome } from "../../dispatch.ts";
import { useHandPlay } from "../useHandPlay.ts";

vi.mock("../../dispatch.ts", () => ({
  dispatchAction: vi.fn(),
  dispatchActionWithOutcome: vi.fn(async () => ({ status: "applied" })),
}));

const FOREST = 1;
const BOLT = 2;
const TITAN = 3;
const CYCLER = 4;
const FLASHBACK = 5;

const playForest: GameAction = { type: "PlayLand", data: { object_id: FOREST, card_id: FOREST } };
const cast = (object_id: ObjectId): GameAction => ({ type: "CastSpell", data: { object_id, card_id: object_id, targets: [] } });
const cycle: GameAction = { type: "ActivateAbility", data: { source_id: CYCLER, ability_index: 0 } };
const landfall: GameAction = { type: "ActivateAbility", data: { source_id: FLASHBACK, ability_index: 0 } };

const sent = () => vi.mocked(dispatchAction).mock.calls.map(([action]) => action);
const ui = () => useUiStore.getState();

describe("useHandPlay", () => {
  beforeEach(() => {
    useGameStore.getState().reset();
    useUiStore.setState(useUiStore.getInitialState());
    usePreferencesStore.setState({ confirmActivations: false });
    useMultiplayerStore.setState({ activePlayerId: 0, isSpectator: false });
    vi.mocked(dispatchAction).mockClear();
    vi.mocked(dispatchActionWithOutcome).mockClear();

    const cycler: GameObject = {
      ...gameObjectFactory.inHand().withId(CYCLER).named("Street Wraith").creature(3, 4).build(),
      abilities: [{ consumes_source: true }] as GameObject["abilities"],
    };
    const waitingFor = buildPriorityWaitingFor();
    useGameStore.setState({
      gameState: buildGameState({
        players: buildPlayers([0, 1]),
        objects: buildObjectMap(
          gameObjectFactory.inHand().withId(FOREST).named("Forest").land().build(),
          gameObjectFactory.inHand().withId(BOLT).named("Lightning Bolt").instant().build(),
          gameObjectFactory.inHand().withId(TITAN).named("Primeval Titan").creature(6, 6).build(),
          cycler,
          gameObjectFactory.inGraveyard().withId(FLASHBACK).named("Faithless Looting").sorcery().build(),
        ),
        waiting_for: waitingFor,
      }),
      waitingFor,
      legalActionsByObject: {
        [FOREST]: [playForest],
        [BOLT]: [cast(BOLT)],
        [CYCLER]: [cycle],
        [FLASHBACK]: [cast(FLASHBACK)],
      } as Record<string, ObjectAction[]>,
    });
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  const hand = () => renderHook(() => useHandPlay()).result;

  it.each([
    ["a land", FOREST, playForest],
    ["a spell", BOLT, cast(BOLT)],
    ["a card that can be cast from the graveyard", FLASHBACK, cast(FLASHBACK)],
  ])("plays %s at once and closes its preview", (_, objectId, action) => {
    vi.useFakeTimers();
    ui().inspectObject(objectId, undefined, "immediate");
    expect(ui().inspectedObjectId).toBe(objectId);
    const { current } = hand();

    expect(current.playable(objectId)).toBe(true);
    current.play(objectId);
    vi.runOnlyPendingTimers();

    expect(sent()).toEqual([action]);
    expect(ui().inspectedObjectId).toBeNull();
  });

  it("does nothing with a card that can't be played now", () => {
    const { current } = hand();

    expect(current.playable(TITAN)).toBe(false);
    current.play(TITAN);

    expect(sent()).toEqual([]);
    expect(ui().pendingAbilityChoice).toBeNull();
  });

  it("asks which one is meant when a card can be played in several ways", () => {
    const ways = [cast(BOLT), cycle] as ObjectAction[];
    useGameStore.setState({ legalActionsByObject: { [BOLT]: ways } });
    useUiStore.setState({ inspectedObjectId: BOLT });

    hand().current.play(BOLT);

    expect(sent()).toEqual([]);
    expect(ui().pendingAbilityChoice).toEqual({ objectId: BOLT, actions: ways });
    expect(ui().inspectedObjectId).toBeNull();
  });

  it("asks before the only action would discard the card", () => {
    hand().current.play(CYCLER);

    expect(sent()).toEqual([]);
    expect(ui().pendingAbilityChoice).toEqual({ objectId: CYCLER, actions: [cycle] });
  });

  it("plays nothing without priority, and still names the cards that have an action", () => {
    const { rerender, result } = renderHook(() => useHandPlay());
    expect(result.current.hasPriority).toBe(true);

    for (const waitingFor of [
      buildPriorityWaitingFor({ data: { player: 1 } }),
      { type: "DeclareAttackers", data: { player: 0, valid_attacker_ids: [] } } as const,
    ]) {
      act(() => useGameStore.setState({ waitingFor }));
      rerender();
      expect(result.current.hasPriority).toBe(false);
      expect(result.current.playable(BOLT)).toBe(false);
      result.current.play(BOLT);
    }

    expect(sent()).toEqual([]);
    expect([...result.current.offeredIds]).toEqual([FOREST, BOLT, CYCLER, FLASHBACK]);
  });

  describe("when a dragged card is let go", () => {
    it("plays it and hands back how that went", async () => {
      await expect(hand().current.release(BOLT, "hand")).resolves.toEqual({ status: "applied" });
      expect(dispatchActionWithOutcome).toHaveBeenCalledExactlyOnceWith(cast(BOLT));
    });

    it("refuses a card that can't be played now", async () => {
      await expect(hand().current.release(TITAN, "hand")).resolves.toMatchObject({ status: "refused" });
      expect(dispatchActionWithOutcome).not.toHaveBeenCalled();
    });

    it("asks where a click would ask", async () => {
      await expect(hand().current.release(CYCLER, "hand")).resolves.toBeNull();
      expect(ui().pendingAbilityChoice).toEqual({ objectId: CYCLER, actions: [cycle] });
    });

    it("asks before a hand card does anything but be played, and lets a card beside the hand do it", async () => {
      useGameStore.setState({ legalActionsByObject: { [BOLT]: [landfall], [FLASHBACK]: [landfall] } as Record<string, ObjectAction[]> });

      await expect(hand().current.release(BOLT, "hand")).resolves.toBeNull();
      expect(ui().pendingAbilityChoice).toEqual({ objectId: BOLT, actions: [landfall] });
      expect(dispatchActionWithOutcome).not.toHaveBeenCalled();

      await expect(hand().current.release(FLASHBACK, "wing")).resolves.toEqual({ status: "applied" });
      expect(dispatchActionWithOutcome).toHaveBeenCalledExactlyOnceWith(landfall);
    });
  });
});
