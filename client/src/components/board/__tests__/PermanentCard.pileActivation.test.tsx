import { act, cleanup, fireEvent, render } from "@testing-library/react";
import type { ReactNode } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { GameAction, ObjectId } from "../../../adapter/types.ts";
import { useBoardInteractionValue } from "../../../game/board/useBoardInteractionValue.ts";
import { dispatchAction } from "../../../game/dispatch.ts";
import { LONG_PRESS_DELAY_MS } from "../../../hooks/useLongPress.ts";
import { useGameStore } from "../../../stores/gameStore.ts";
import { useMultiplayerStore } from "../../../stores/multiplayerStore.ts";
import { useUiStore } from "../../../stores/uiStore.ts";
import { buildObjectMap, gameObjectFactory } from "../../../test/factories/gameObjectFactory.ts";
import { buildGameState, buildPlayers, buildPriorityWaitingFor } from "../../../test/factories/gameStateFactory.ts";
import { buildPlayerBattlefieldView } from "../../../viewmodel/gameStateView.ts";
import { BoardInteractionContext } from "../BoardInteractionContext.tsx";
import { GroupedPermanentDisplay } from "../GroupedPermanent.tsx";
import { PermanentCard } from "../PermanentCard.tsx";

vi.mock("../../../game/dispatch.ts", () => ({ dispatchAction: vi.fn() }));
vi.mock("../../card/CardImage.tsx", () => ({ CardImage: () => null }));

const PILE = [11, 12, 13, 14, 15, 16];

const sacrificeFor = (source_id: ObjectId): GameAction => ({
  type: "ActivateAbility",
  data: { source_id, ability_index: 0 },
});

/** The board, after the short pause that the rings wait for (`priorityAffordancePause.test.tsx`). */
function Board({ children }: { children: ReactNode }) {
  const value = { ...useBoardInteractionValue(), showActivationRings: true };
  return <BoardInteractionContext.Provider value={value}>{children}</BoardInteractionContext.Provider>;
}

function renderPile() {
  const [group] = buildPlayerBattlefieldView(useGameStore.getState().gameState, 0, false).creatures;
  expect(group.ids).toEqual(PILE);
  const { container } = render(
    <GroupedPermanentDisplay group={group} rowType="creatures" renderMode="collapsed" onExpand={() => {}} />,
    { wrapper: Board },
  );
  return container.querySelector<HTMLElement>("[data-permanent-card]")!;
}

const ring = (card: HTMLElement) => card.querySelector('[data-card-affordance-highlight="true"]');

describe("the click on a permanent of the classic board", () => {
  beforeEach(() => {
    useGameStore.getState().reset();
    useUiStore.setState(useUiStore.getInitialState());
    useMultiplayerStore.setState({ activePlayerId: 0, isSpectator: false });
    vi.mocked(dispatchAction).mockClear();
    const waitingFor = buildPriorityWaitingFor();
    useGameStore.setState({
      gameState: buildGameState({
        players: buildPlayers([0, 1]),
        objects: buildObjectMap(
          ...PILE.map((id) => gameObjectFactory.withId(id).named("Goblin").creature(1, 1).onBattlefield().build()),
        ),
        battlefield: PILE,
        waiting_for: waitingFor,
      }),
      waitingFor,
    });
  });
  afterEach(() => {
    cleanup();
    vi.useRealTimers();
  });

  it("lights a pile up and uses it when only a later member has an ability", () => {
    useGameStore.setState({ legalActionsByObject: { 13: [sacrificeFor(13)], 15: [sacrificeFor(15)] } });
    const card = renderPile();

    expect(ring(card)?.className).toContain("ring-cyan-400");
    fireEvent.click(card);

    expect(vi.mocked(dispatchAction).mock.calls).toEqual([[sacrificeFor(13)]]);
  });

  it("takes back a tap for mana of a later member", () => {
    act(() => useGameStore.setState((s) => ({
      gameState: { ...s.gameState!, derived: { undoable_mana_taps: [14] } },
    })));
    const card = renderPile();

    expect(ring(card)?.className).toContain("ring-amber-400/40");
    fireEvent.click(card);

    expect(vi.mocked(dispatchAction).mock.calls).toEqual([[{ type: "UntapLandForMana", data: { object_id: 14 } }]]);
  });

  it("leaves a pile without any use unlit, and a click selects it", () => {
    const card = renderPile();

    expect(ring(card)).toBeNull();
    fireEvent.click(card);

    expect(dispatchAction).not.toHaveBeenCalled();
    expect(useUiStore.getState().selectedObjectId).toBe(11);
  });

  // The first step of a click: the press has shown the card, so its click is spent.
  it("swallows the click that ends a long press, and only that one", () => {
    vi.useFakeTimers();
    useGameStore.setState({ legalActionsByObject: { 11: [sacrificeFor(11)] } });
    const { container } = render(<PermanentCard objectId={11} />, { wrapper: Board });
    const card = container.querySelector<HTMLElement>("[data-permanent-card]")!;

    fireEvent.pointerDown(card, { isPrimary: true, button: 0, pointerId: 1, pointerType: "touch" });
    act(() => { vi.advanceTimersByTime(LONG_PRESS_DELAY_MS); });
    fireEvent.pointerUp(card, { isPrimary: true, button: 0, pointerId: 1, pointerType: "touch" });
    fireEvent.click(card);
    expect(useUiStore.getState().inspectedObjectId).toBe(11);
    expect(dispatchAction).not.toHaveBeenCalled();

    fireEvent.click(card);
    expect(vi.mocked(dispatchAction).mock.calls).toEqual([[sacrificeFor(11)]]);
  });
});
