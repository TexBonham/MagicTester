import { act, renderHook } from "@testing-library/react";
import type { ReactNode } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { ViewerInteraction } from "../../../adapter/generated/interaction";
import type { GameAction, ObjectId, WaitingFor } from "../../../adapter/types.ts";
import {
  BoardInteractionContext,
  type BoardInteractionState,
} from "../../../components/board/BoardInteractionContext.tsx";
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
import { applyBlockClick } from "../../choiceDraft.ts";
import { dispatchAction } from "../../dispatch.ts";
import { useBoardInteractionValue } from "../useBoardInteractionValue.ts";
import { usePermanentActivation, type PermanentActivationOptions } from "../usePermanentActivation.ts";

vi.mock("../../dispatch.ts", () => ({ dispatchAction: vi.fn() }));

const BEAR = 1;
const BLADE = 2;
const SOURCE = 9;
const PILE = [11, 12, 13, 14, 15, 16];

const ability = (source_id: ObjectId, ability_index = 0): GameAction => ({
  type: "ActivateAbility",
  data: { source_id, ability_index },
});

function seed(waitingFor: WaitingFor) {
  const bear = gameObjectFactory.withId(BEAR).named("Grizzly Bears").creature(2, 2).onBattlefield().build();
  const blade = gameObjectFactory.withId(BLADE).named("Bonesplitter").artifact().onBattlefield().build();
  const gameState = buildGameState({
    players: buildPlayers([0, 1]),
    objects: buildObjectMap(
      { ...bear, attachments: [BLADE] },
      { ...blade, attached_to: { type: "Object", data: BEAR } },
      gameObjectFactory.withId(SOURCE).named("Altar").artifact().inGraveyard().build(),
      ...PILE.map((id) => gameObjectFactory.withId(id).named("Goblin").creature(1, 1).onBattlefield().build()),
    ),
    battlefield: [BEAR, BLADE, ...PILE],
    waiting_for: waitingFor,
  });
  useGameStore.setState({ gameState, waitingFor });
}

/** Everything the board can offer a permanent, all at once. */
const EVERYTHING: BoardInteractionState = {
  activatableObjectIds: new Set([BEAR, BLADE]),
  blockableAttackerIds: new Set([BEAR]),
  boardChoiceObjectIds: new Set([BEAR]),
  committedAttackerIds: new Set(),
  committedBlockerIds: new Set(),
  incomingAttackerCounts: new Map(),
  manaTappableObjectIds: new Set(),
  selectableSacrificeObjectIds: new Set([BEAR]),
  selectableManaCostCreatureIds: new Set([BEAR]),
  showActivationRings: true,
  undoableTapObjectIds: new Set([BEAR]),
  validAttackerIds: new Set([BEAR]),
  validTargetObjectIds: new Set([BEAR]),
};

function bear(board: Partial<BoardInteractionState> = {}, options?: PermanentActivationOptions) {
  const wrapper = ({ children }: { children: ReactNode }) => (
    <BoardInteractionContext.Provider value={{ ...EVERYTHING, ...board }}>{children}</BoardInteractionContext.Provider>
  );
  return renderHook(() => usePermanentActivation(BEAR, options), { wrapper }).result;
}

const sent = () => vi.mocked(dispatchAction).mock.calls.map(([action]) => action);
const ui = () => useUiStore.getState();
const press = () => ({ clientX: 30, clientY: 40, stopPropagation: vi.fn() });

const sacrifice = (count: number): WaitingFor => ({
  type: "EffectZoneChoice",
  data: {
    player: 0, cards: [BEAR, ...PILE], count, source_id: SOURCE,
    effect_kind: "Sacrifice", zone: "Battlefield", destination: null,
  },
});
// The cost's own creatures are not all on the battlefield, so it is no choice on the board.
const tapCreatures: WaitingFor = {
  type: "PayCost",
  data: {
    player: 0, kind: { type: "TapCreatures", mode: "Fixed" }, choices: [BEAR, SOURCE],
    count: 1, min_count: 1, resume: { type: "Resolution" },
  },
};
const declareAttackers: WaitingFor = { type: "DeclareAttackers", data: { player: 0, valid_attacker_ids: [BEAR] } };
const declareBlockers: WaitingFor = {
  type: "DeclareBlockers",
  data: { player: 0, valid_blocker_ids: [BEAR], valid_block_targets: { [BEAR]: [SOURCE] } },
};
const equip: WaitingFor = { type: "EquipTarget", data: { player: 0, equipment_id: BLADE, valid_targets: [BEAR] } };

beforeEach(() => {
  useGameStore.getState().reset();
  useUiStore.setState(useUiStore.getInitialState());
  useMultiplayerStore.setState({ activePlayerId: 0, isSpectator: false });
  vi.mocked(dispatchAction).mockClear();
  seed(buildPriorityWaitingFor());
  useGameStore.setState({ legalActionsByObject: { [BEAR]: [ability(BEAR)], [BLADE]: [ability(BLADE)] } });
});

/**
 * The steps of a click, in the order the prompts take it. Every row offers the
 * permanent everything (`EVERYTHING`) and takes away only what the steps above
 * it needed, so each one also says that it comes before those below. The first
 * step, a long press that swallows the click, belongs to the card that was
 * pressed: `PermanentCard.pileActivation.test.tsx`.
 */
describe("usePermanentActivation: the steps of a click in their order", () => {
  it("2: opens the debug menu where the click was, whatever else is offered", () => {
    seed(sacrifice(1));
    useUiStore.setState({ debugInteractionMode: true });
    const override = vi.fn();
    const click = press();

    bear({}, { onPrimaryClickOverride: override }).current.activate(click);

    expect(ui().debugContextMenu).toEqual({ objectId: BEAR, x: 30, y: 40, surface: "game" });
    expect(click.stopPropagation).toHaveBeenCalledOnce();
    expect(override).not.toHaveBeenCalled();
    expect(sent()).toEqual([]);
  });

  it("3: lets the override answer, such as a pile that asks for its members", () => {
    seed(sacrifice(1));
    const override = vi.fn();
    const click = press();

    bear({}, { onPrimaryClickOverride: override }).current.activate(click);

    expect(override).toHaveBeenCalledOnce();
    expect(click.stopPropagation).toHaveBeenCalledOnce();
    expect(sent()).toEqual([]);
  });

  it("4: sends a choice of one permanent at once", () => {
    seed(sacrifice(1));
    const { current } = bear();

    expect(current.can).toBe("choose");
    current.activate();

    expect(sent()).toEqual([{ type: "SelectCards", data: { cards: [BEAR] } }]);
  });

  it("4: collects a choice of several, up to its number", () => {
    seed(sacrifice(2));
    const result = bear();

    act(() => result.current.activate());
    expect(ui().selectedCardIds).toEqual([BEAR]);
    // Two others fill it: nothing more goes in.
    act(() => useUiStore.setState({ selectedCardIds: [PILE[0], PILE[1]] }));
    expect(result.current.can).toBeNull();
    act(() => result.current.activate());
    expect(ui().selectedCardIds).toEqual([PILE[0], PILE[1]]);
    // One that is in can still be taken out.
    act(() => useUiStore.setState({ selectedCardIds: [PILE[0], BEAR] }));
    expect(result.current.can).toBe("choose");
    act(() => result.current.activate());
    expect(ui().selectedCardIds).toEqual([PILE[0]]);
    expect(sent()).toEqual([]);
  });

  it("5: collects the creatures tapped for a cost, up to its number", () => {
    seed(tapCreatures);
    useUiStore.setState({ combatMode: "attackers" });
    const result = bear();

    expect(result.current.boardChoice).toBeNull();
    expect(result.current.can).toBe("choose");
    act(() => result.current.activate());
    expect(ui().selectedCardIds).toEqual([BEAR]);
    act(() => useUiStore.setState({ selectedCardIds: [SOURCE] }));
    expect(result.current.can).toBeNull();
    act(() => result.current.activate());
    expect(ui().selectedCardIds).toEqual([SOURCE]);
    expect(ui().selectedAttackers).toEqual([]);
  });

  it("6: takes a creature into the attack and out again", () => {
    seed(declareAttackers);
    useUiStore.setState({ combatMode: "attackers" });
    const result = bear();

    expect(result.current.can).toBe("attack");
    act(() => result.current.activate());
    expect(ui().selectedAttackers).toEqual([BEAR]);
    act(() => result.current.activate());
    expect(ui().selectedAttackers).toEqual([]);
    expect(sent()).toEqual([]);
  });

  it("6: does nothing with a creature that can't attack, not even select it", () => {
    seed(declareAttackers);
    useUiStore.setState({ combatMode: "attackers" });
    const { current } = bear({ validAttackerIds: new Set() });

    expect(current.can).toBeNull();
    current.activate();

    expect(ui().selectedAttackers).toEqual([]);
    expect(ui().selectedObjectId).toBeNull();
    expect(sent()).toEqual([]);
  });

  it("6: hands the attack step to a view that takes it over", () => {
    seed(declareAttackers);
    useUiStore.setState({ combatMode: "attackers" });
    const onAttack = vi.fn();

    bear({}, { onAttack }).current.activate();
    expect(onAttack).toHaveBeenCalledExactlyOnceWith(BEAR);
    expect(ui().selectedAttackers).toEqual([]);

    bear({ validAttackerIds: new Set() }, { onAttack }).current.activate();
    expect(onAttack).toHaveBeenCalledOnce();
  });

  it("7: picks a blocker, and names only creatures the blocks still have room for", () => {
    seed(declareBlockers);
    const offer = seedBlockRooms({ [BEAR]: [1] });
    useUiStore.setState({ combatMode: "blockers", combatClickHandler: (id) => applyBlockClick(offer, id) });
    const result = bear();

    expect(result.current.can).toBe("block");
    act(() => result.current.activate());
    expect(ui().pendingBlocker).toBe(BEAR);
    expect(sent()).toEqual([]);

    act(() => { seedBlockRooms({}); });
    expect(result.current.can).toBeNull();
  });

  it("7: names an attacker while the picked blocker can block it", () => {
    seed({
      type: "DeclareBlockers",
      data: { player: 0, valid_blocker_ids: [SOURCE], valid_block_targets: { [SOURCE]: [BEAR] } },
    });
    seedBlockRooms({ [SOURCE]: [1] });
    const handler = vi.fn();
    useUiStore.setState({ combatMode: "blockers", combatClickHandler: handler });
    const result = bear();
    expect(result.current.can).toBeNull();

    act(() => useUiStore.setState({ pendingBlocker: SOURCE }));
    expect(result.current.can).toBe("block");
    result.current.activate();
    expect(handler).toHaveBeenCalledExactlyOnceWith(BEAR);
  });

  it("8: moves an Equipment onto the creature", () => {
    seed(equip);
    const { current } = bear();

    expect(current.can).toBe("target");
    current.activate();

    expect(sent()).toEqual([{ type: "Equip", data: { equipment_id: BLADE, target_id: BEAR } }]);
  });

  it("9: chooses the permanent as the target", () => {
    const { current } = bear();

    expect(current.can).toBe("target");
    current.activate();

    expect(sent()).toEqual([{ type: "ChooseTarget", data: { target: { Object: BEAR } } }]);
  });

  /** The Equipment on the bear can be used as well, so a click with no other use would open the attachments. */
  const attachmentCanBeUsed = () => useGameStore.setState({
    viewerInteraction: {
      attachmentViews: { [BEAR]: { hostId: BEAR, cards: [{ objectId: BLADE, submission: {} }] } },
    } as unknown as ViewerInteraction,
  });

  it("10: uses the permanent's only ability, before those of its attachments", () => {
    attachmentCanBeUsed();
    const { current } = bear({ validTargetObjectIds: new Set() });

    expect(current.attachmentsActionable).toBe(true);
    expect(current.can).toBe("use");
    current.activate();

    expect(sent()).toEqual([ability(BEAR)]);
    expect(ui().attachmentFanHostId).toBeNull();
  });

  it("10: asks which one when there are several", () => {
    useGameStore.setState({ legalActionsByObject: { [BEAR]: [ability(BEAR, 0), ability(BEAR, 1)] } });

    bear({ validTargetObjectIds: new Set() }).current.activate();

    expect(sent()).toEqual([]);
    expect(ui().pendingAbilityChoice).toEqual({
      objectId: BEAR,
      actions: [ability(BEAR, 0), ability(BEAR, 1)],
    });
  });

  it("10: does nothing when the ability has gone since the board was drawn", () => {
    useGameStore.setState({ legalActionsByObject: {} });
    const { current } = bear({ validTargetObjectIds: new Set() });

    expect(current.can).toBe("use");
    current.activate();

    expect(sent()).toEqual([]);
    expect(ui().selectedObjectId).toBeNull();
  });

  const nothingToUse = { validTargetObjectIds: new Set<number>(), activatableObjectIds: new Set([BLADE]) };

  it("11: takes a tap for mana back, before it shows the attachments", () => {
    attachmentCanBeUsed();
    const { current } = bear(nothingToUse);

    expect(current.can).toBe("untap");
    current.activate();

    expect(sent()).toEqual([{ type: "UntapLandForMana", data: { object_id: BEAR } }]);
    expect(ui().attachmentFanHostId).toBeNull();
  });

  const nothingAtAll = { ...nothingToUse, undoableTapObjectIds: new Set<number>() };

  it("12: opens the attachments when one of them can be chosen", () => {
    attachmentCanBeUsed();
    useUiStore.setState({ inspectedObjectId: BEAR });
    const { current } = bear(nothingAtAll);

    expect(current.can).toBeNull();
    current.activate();

    expect(ui().attachmentFanHostId).toBe(BEAR);
    expect(ui().inspectedObjectId).toBeNull();
    expect(ui().selectedObjectId).toBeNull();
  });

  it("12: selects the permanent as well when an attachment can only be used", () => {
    useUiStore.setState({ selectedObjectId: BEAR });

    bear(nothingAtAll).current.activate();

    expect(ui().attachmentFanHostId).toBe(BEAR);
    expect(ui().selectedObjectId).toBe(BEAR);
  });

  const inert = { ...nothingAtAll, activatableObjectIds: new Set<number>() };

  it("13: selects the permanent, and again lets go of it", () => {
    const result = bear(inert);

    expect(result.current.can).toBeNull();
    act(() => result.current.activate());
    expect(ui().selectedObjectId).toBe(BEAR);
    act(() => result.current.activate());
    expect(ui().selectedObjectId).toBeNull();
    expect(sent()).toEqual([]);
  });

  describe("on a narrow screen", () => {
    const width = window.innerWidth;
    beforeEach(() => Object.defineProperty(window, "innerWidth", { configurable: true, value: 800 }));
    afterEach(() => Object.defineProperty(window, "innerWidth", { configurable: true, value: width }));

    it("13: shows the card large", () => {
      bear(inert).current.activate({ ...press(), pointerType: "touch" });

      expect(ui().inspectedObjectId).toBe(BEAR);
      expect(ui().previewSticky).toBe(true);
      expect(ui().selectedObjectId).toBeNull();
    });
  });
});

/** Piles read what the board really offers, through `useBoardInteractionValue`. */
describe("usePermanentActivation on a pile", () => {
  function Board({ children }: { children: ReactNode }) {
    return (
      <BoardInteractionContext.Provider value={useBoardInteractionValue()}>{children}</BoardInteractionContext.Provider>
    );
  }
  const pile = (objectId = PILE[0], options: PermanentActivationOptions = {}) =>
    renderHook(() => usePermanentActivation(objectId, { pileIds: PILE, ...options }), { wrapper: Board }).result;

  it("acts through the first member that can be used", () => {
    useGameStore.setState({ legalActionsByObject: { [PILE[2]]: [ability(PILE[2])], [PILE[4]]: [ability(PILE[4])] } });
    const { current } = pile();

    expect(current.can).toBe("use");
    expect(current.actsThrough).toBe(PILE[2]);
    current.activate();

    expect(sent()).toEqual([ability(PILE[2])]);
  });

  it("acts through the member on show while that one can be used", () => {
    useGameStore.setState({ legalActionsByObject: { [PILE[0]]: [ability(PILE[0])], [PILE[3]]: [ability(PILE[3])] } });
    const { current } = pile(PILE[3]);

    expect(current.actsThrough).toBe(PILE[3]);
    current.activate();

    expect(sent()).toEqual([ability(PILE[3])]);
  });

  it("names the member it asks about when that one has several abilities", () => {
    const actions = [ability(PILE[2], 0), ability(PILE[2], 1)];
    useGameStore.setState({ legalActionsByObject: { [PILE[2]]: actions } });

    pile().current.activate();

    expect(ui().pendingAbilityChoice).toEqual({ objectId: PILE[2], actions });
  });

  it.each<[string, WaitingFor, GameAction]>([
    ["target", targetSelectionWaitingForFactory
      .withData({ selection: buildTargetSelectionProgress({ current_legal_targets: [{ Object: PILE[3] }, { Object: PILE[5] }] }) })
      .forPlayer(0)
      .build(), { type: "ChooseTarget", data: { target: { Object: PILE[3] } } }],
    ["choose", {
      type: "EffectZoneChoice",
      data: {
        player: 0, cards: [PILE[3], PILE[5]], count: 1, source_id: SOURCE,
        effect_kind: "Sacrifice", zone: "Battlefield", destination: null,
      },
    }, { type: "SelectCards", data: { cards: [PILE[3]] } }],
  ])("answers a prompt that names only some members: %s", (use, waitingFor, action) => {
    seed(waitingFor);
    const { current } = pile();

    expect(current.can).toBe(use);
    current.activate();

    expect(sent()).toEqual([action]);
  });

  it("sends the first member that can attack to a view that takes the attack over", () => {
    seed({ type: "DeclareAttackers", data: { player: 0, valid_attacker_ids: [PILE[1], PILE[2]] } });
    useUiStore.setState({ combatMode: "attackers" });
    const onAttack = vi.fn();

    pile(PILE[0], { onAttack }).current.activate();

    expect(onAttack).toHaveBeenCalledExactlyOnceWith(PILE[1]);
  });

  it("selects the member on show when none can be used", () => {
    const { current } = pile();

    expect(current.can).toBeNull();
    expect(current.actsThrough).toBe(PILE[0]);
    current.activate();

    expect(ui().selectedObjectId).toBe(PILE[0]);
  });
});
