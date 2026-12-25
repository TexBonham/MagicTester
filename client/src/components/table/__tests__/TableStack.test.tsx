import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { GameState, StackEntry, StackEntryDisplay, WaitingFor } from "../../../adapter/types";
import { dispatchAction } from "../../../game/dispatch";
import { useGameStore } from "../../../stores/gameStore";
import { useMultiplayerStore } from "../../../stores/multiplayerStore";
import { useUiStore } from "../../../stores/uiStore";
import { gameObjectFactory } from "../../../test/factories/gameObjectFactory";
import { buildStackEntry, buildTargetSelectionWaitingFor, gameStateFactory } from "../../../test/factories/gameStateFactory";
import { setGameStoreForTest } from "../../../test/helpers/gameStoreHelpers";
import { TableStack } from "../TableStack";

vi.mock("../../../game/dispatch", () => ({ dispatchAction: vi.fn() }));

const trigger = (id: number): StackEntry => buildStackEntry({
  id, source_id: 10, controller: 0,
  kind: { type: "TriggeredAbility", data: { source_id: 10, source_name: "Scute Swarm", ability: { targets: [] }, description: "Create a token that's a copy of ~." } } as never,
});
const SWORDS = buildStackEntry({ id: 40, source_id: 40, controller: 1 });
const DETAILS: Record<string, StackEntryDisplay> = {
  40: { source_name: "Swords to Plowshares", kind_label: "Spell", controller: 1, targets: [{ target: { Object: 10 }, label: "Omnath, Locus of Mana" }, { target: { Player: 0 }, label: "Player 1" }] },
  ...Object.fromEntries([20, 21, 22].map((id) => [id, { source_name: "Scute Swarm", kind_label: "Triggered Ability", ability_kind: { type: "Triggered" }, controller: 0 }])),
};

interface Around {
  groups?: { representative: number; count: number; member_ids: number[] }[];
  waitingFor?: WaitingFor;
  details?: Record<string, StackEntryDisplay>;
  connectionLost?: boolean;
}
function show(stack: StackEntry[], { groups, waitingFor, details = DETAILS, connectionLost = false }: Around = {}) {
  const state = gameStateFactory.withPlayers(0, 1, 2)
    .withObjects(
      gameObjectFactory.creature(1, 1).named("Omnath, Locus of Mana").withId(10).build(),
      gameObjectFactory.instant().named("Swords to Plowshares").ownedBy(1).withId(40).build({ zone: "Stack" }),
    )
    .priority(0)
    .build({ derived: { stack_entry_details: details, stack_display_groups: groups } } as never);
  setGameStoreForTest({ gameState: { ...state, stack, ...(waitingFor ? { waiting_for: waitingFor } : {}) } as GameState, gameMode: "ai", soloPractice: true });
  return render(<TableStack connectionLost={connectionLost} />);
}
const SWORDS_CAN_BE_CHOSEN = buildTargetSelectionWaitingFor({
  data: { player: 0, selection: { current_slot: 0, current_legal_targets: [{ Object: 40 }] } },
} as never);
const panel = () => screen.getByTestId("stack-panel");
const entries = () => [...document.querySelectorAll<HTMLElement>("[data-stack-entry]")];

beforeEach(() => act(() => useMultiplayerStore.setState({ activePlayerId: 0, isSpectator: false, playerNames: new Map() })));
afterEach(() => {
  cleanup();
  vi.clearAllMocks();
  act(() => {
    useGameStore.getState().reset();
    useUiStore.setState(useUiStore.getInitialState(), true);
  });
});

describe("the stack of the table view", () => {
  it("says that it is empty", () => {
    show([]);
    expect(panel()).toHaveTextContent("StackEmpty");
    expect(entries()).toEqual([]);
  });

  it("has what resolves next on top, with who and at what", () => {
    show([trigger(20), SWORDS]);

    expect(entries().map((entry) => entry.dataset.stackEntry)).toEqual(["40", "20"]);
    expect(entries()[0]).toHaveTextContent("Swords to PlowsharesOpponent 1, aimed at Omnath, Locus of Mana and you");
    expect(entries()[1]).toHaveTextContent("Scute SwarmYou, Triggered abilityCreate a token that's a copy of Scute Swarm.");
    expect(within(panel()).queryByRole("button")).toBeNull();
  });

  it("says X, the kicker and the chosen modes", () => {
    const [detail, modes] = [DETAILS[40], ["Exile target creature.", "Its controller gains life."]];
    show([SWORDS], { details: { 40: {
      ...detail, targets: [], selected_mode_labels: modes, paid: [{ type: "XValue", data: { value: 4 } }, { type: "Kicked", data: { count: 2 } }],
    } }, waitingFor: SWORDS_CAN_BE_CHOSEN });

    expect(entries()[0]).toHaveTextContent("Swords to PlowsharesOpponent 1, X=4, kicked ×2Exile target creature.Its controller gains life.");
    expect(within(panel()).getByRole("button")).toHaveAccessibleName(
      "Swords to Plowshares, Opponent 1, X=4, kicked ×2, Exile target creature., Its controller gains life., Can be chosen");
  });

  it("counts entries that the engine folds into one", () => {
    show([trigger(20), trigger(21), trigger(22)], { groups: [{ representative: 22, count: 3, member_ids: [20, 21, 22] }] });
    expect(entries()).toHaveLength(1);
    expect(entries()[0]).toHaveTextContent("Scute Swarm ×3");
    expect(entries()[0].dataset.groupedIds).toBe("20 21 22");
  });

  it("lets a spell on it be chosen as a target, and says so", () => {
    show([trigger(20), SWORDS], {
      waitingFor: SWORDS_CAN_BE_CHOSEN,
    });
    const swords = within(panel()).getByRole("button", { name: "Swords to Plowshares, Opponent 1, aimed at Omnath, Locus of Mana and you, Can be chosen" });
    fireEvent.click(swords);

    expect(dispatchAction).toHaveBeenCalledExactlyOnceWith({ type: "ChooseTarget", data: { target: { Object: 40 } } });
    expect(within(panel()).getAllByRole("button")).toHaveLength(1);
  });

  it("lets nothing be chosen while the engine doesn't answer", () => {
    show([SWORDS], { waitingFor: SWORDS_CAN_BE_CHOSEN, connectionLost: true });
    expect(entries()[0].closest("[inert]")).not.toBeNull();
    cleanup();

    show([SWORDS], { waitingFor: SWORDS_CAN_BE_CHOSEN });
    expect(entries()[0].closest("[inert]")).toBeNull();
  });

  it("shows the card in the preview while the pointer is on an entry", async () => {
    show([SWORDS]);
    await userEvent.hover(entries()[0]);
    await vi.waitFor(() => expect(useUiStore.getState().inspectedObjectId).toBe(40));
  });
});
