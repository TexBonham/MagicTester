/** The game page's prompts and the table's own decision, in one box: which is shown, and that no press answers twice. */
import { act, cleanup, createEvent, fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter, Route, Routes } from "react-router";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { AttackTarget, GameState, ObjectAction } from "../../adapter/types";
import { dispatchAction, undoLastAction } from "../../game/dispatch";
import { useGameStore, type GameStore } from "../../stores/gameStore";
import { useMultiplayerStore } from "../../stores/multiplayerStore";
import { usePreferencesStore } from "../../stores/preferencesStore";
import { useUiStore } from "../../stores/uiStore";
import { buildEngineAdapterMock, mockLocalPosition } from "../../test/factories/engineAdapterFactory";
import { gameObjectFactory } from "../../test/factories/gameObjectFactory";
import { buildStackEntry, buildTargetSelectionWaitingFor, gameStateFactory } from "../../test/factories/gameStateFactory";
import { setGameStoreForTest } from "../../test/helpers/gameStoreHelpers";
import { setWindowSize } from "../../test/helpers/windowSize";
import { GamePage } from "../GamePage";

vi.mock("../../providers/GameProvider.tsx", () => ({ GameProvider: ({ children }: { children: React.ReactNode }) => <>{children}</> }));
vi.mock("../../game/dispatch.ts", async (original) => ({
  ...await original<typeof import("../../game/dispatch")>(),
  dispatchAction: vi.fn(async () => undefined),
  undoLastAction: vi.fn(async () => undefined),
}));
vi.mock("../../hooks/useCardImage.ts", () => ({
  useCardImage: () => ({ src: "card.png", isLoading: false, isRotated: false, isFlip: false }),
  useCardBackImage: () => ({ src: null, isLoading: false }),
}));
vi.mock("../../audio/useAudioContext.ts", () => ({ useAudioContext: () => undefined }));
vi.mock("../../hooks/useGameplayPreferencesSync.ts", () => ({ useGameplayPreferencesSync: () => undefined }));
vi.mock("../../hooks/useCardDataMeta.ts", () => ({ useCardDataMeta: () => null, formatRelativeDate: () => "" }));

const creature = (id: number, name: string, owner = 0) => gameObjectFactory.creature(2, 2).named(name).ownedBy(owner).withId(id).build();
const library = (id: number, name: string) => gameObjectFactory.sorcery().named(name).withId(id).build({ zone: "Library" });
const TABLE = gameStateFactory
  .withPlayers({ id: 0, library: [70, 71] }, 1, 2, 3)
  .withObjects(
    creature(10, "Bear"), creature(11, "Boar"), creature(20, "Wolf", 1), creature(21, "Fox", 1),
    library(70, "Cultivate"), library(71, "Harrow"),
    gameObjectFactory.instant().named("Opt").ownedBy(1).withId(40).build({ zone: "Stack" }),
  )
  .onTurn(5).activePlayer(0).inPhase("PreCombatMain");
const DERIVED = { derived: { turn: { owner: { type: "Individual", data: 0 } }, pass_destination: { type: "Step", data: "End" } } } as never;
const PRIORITY = TABLE.priority(0).build(DERIVED);
const asks = (waitingFor: object, extra: Partial<GameState> = {}) =>
  TABLE.waitingFor(waitingFor as GameState["waiting_for"]).build({ ...(DERIVED as object), ...extra } as never);
const SEARCH = asks({ type: "SearchChoice", data: { player: 0, cards: [70, 71], count: 1 } });

function open(gameState: GameState, store: Omit<Partial<GameStore>, "gameState"> = {}) {
  setGameStoreForTest({ gameId: "g", gameMode: "ai", gameState, soloPractice: true, legalActions: [], legalActionsByObject: {}, ...store });
  return render(
    <MemoryRouter initialEntries={["/game/g?mode=ai&difficulty=Passive&format=Commander&players=4&match=bo1"]}>
      <Routes><Route path="/game/:id" element={<GamePage />} /></Routes>
    </MemoryRouter>,
  );
}
/** What the engine says next. */
const next = (gameState: GameState) => act(() => useGameStore.setState({ gameState, waitingFor: gameState.waiting_for }));
const box = () => screen.getByRole("region", { name: "Your decision" });
const ownDecision = () => box().querySelector("[data-table-decision]");
const button = (name: string | RegExp) => within(box()).getByRole("button", { name });
const sent = () => vi.mocked(dispatchAction).mock.calls.map(([action]) => action);
const ui = () => useUiStore.getState();

let restoreWindow: () => void;
beforeEach(() => {
  restoreWindow = setWindowSize(1536, 864);
  localStorage.clear();
  act(() => {
    useMultiplayerStore.setState({ activePlayerId: 0, isSpectator: false, actionPending: false, playerNames: new Map() });
    usePreferencesStore.setState({ dismissedFlowHelpNudge: true, dismissedSandboxToolsNudge: true, dismissedReportCardNudge: true });
  });
});
afterEach(() => {
  cleanup();
  vi.clearAllMocks();
  act(() => {
    restoreWindow();
    useGameStore.getState().reset();
    useGameStore.setState({ soloPractice: false });
    useUiStore.setState(useUiStore.getInitialState(), true);
    usePreferencesStore.setState(usePreferencesStore.getInitialState(), true);
  });
});

describe("what the box shows", () => {
  it("is the prompt while one is open, then the turn again, with the tools at both", async () => {
    open(PRIORITY, {
      adapter: buildEngineAdapterMock(PRIORITY),
      stateHistory: [{ state: PRIORITY, scope: mockLocalPosition(PRIORITY).scope!, logSeq: 0 }],
      localPosition: mockLocalPosition(PRIORITY),
    });
    expect(ownDecision()).toHaveTextContent("Your main phase");

    next(SEARCH);
    expect(ownDecision()).toBeNull();
    expect(button("Cultivate")).toBeInTheDocument();
    await userEvent.click(button("Undo"));
    expect(undoLastAction).toHaveBeenCalledOnce();

    next(PRIORITY);
    expect(ownDecision()).toHaveTextContent("Your main phase");
    expect(within(box()).queryByRole("button", { name: "Cultivate" })).toBeNull();
  });

  it("is a card's abilities when a click asks for them", () => {
    open(PRIORITY);
    const actions = [0, 1].map((ability_index) => ({ type: "ActivateAbility", data: { source_id: 10, ability_index } })) as ObjectAction[];
    act(() => {
      useGameStore.setState({ legalActionsByObject: { 10: actions } });
      ui().setPendingAbilityChoice({ objectId: 10, actions });
    });
    expect(ownDecision()).toBeNull();
    expect(within(box()).getByRole("dialog")).toBeInTheDocument();

    act(() => ui().setPendingAbilityChoice(null));
    expect(ownDecision()).not.toBeNull();
  });

  it("asks for targets on the table, and a spell on the stack can be one", () => {
    const state = asks(buildTargetSelectionWaitingFor({
      data: { player: 0, selection: { current_slot: 0, current_legal_targets: [{ Object: 40 }] }, target_slots: [{ legal_targets: [{ Object: 40 }] }] },
    } as never), { stack: [buildStackEntry({ id: 40, source_id: 40, controller: 1 })] });
    open(state);

    expect(within(box()).getByRole("dialog")).toHaveTextContent("Choose a target");
    fireEvent.click(within(screen.getByRole("region", { name: "Stack" })).getByRole("button", { name: /^Opt, .*Can be chosen$/ }));
    expect(sent()).toEqual([{ type: "ChooseTarget", data: { target: { Object: 40 } } }]);
  });

  it("calls the players what the table calls them: the stored name is the same for every opponent", () => {
    const targets = [1, 2, 3].map((Player) => ({ Player }));
    open(asks(buildTargetSelectionWaitingFor({
      data: { player: 0, selection: { current_slot: 0, current_legal_targets: targets }, target_slots: [{ legal_targets: targets }] },
    } as never)));
    act(() => useMultiplayerStore.setState({ playerNames: new Map([[0, "You"], [1, "Kenrith"], [2, "Kenrith"], [3, "Kenrith"]]) }));
    const choices = () => screen.getAllByRole("button", { name: /^Choose: / }).map((choice) => choice.textContent);
    expect(choices()).toEqual(["Choose: Opponent 1", "Choose: Opponent 2", "Choose: Opponent 3"]);

    act(() => usePreferencesStore.getState().setSoloView("classic"));
    expect(choices()).toEqual(["Choose: Kenrith", "Choose: Kenrith", "Choose: Kenrith"]);
    act(() => usePreferencesStore.getState().setSoloView("table"));
    expect(choices()).toEqual(["Choose: Opponent 1", "Choose: Opponent 2", "Choose: Opponent 3"]);
  });

  it("lets a cost be paid with an opponent's permanents: they are picked in the open row, and confirmed here", async () => {
    const dispatch = vi.fn<GameStore["dispatch"]>(async () => []);
    open(asks({
      type: "PayCost",
      data: { player: 0, kind: { type: "TapCreatures" }, choices: [20, 21], count: 2, min_count: 2, resume: { type: "Ability" } },
    }), { dispatch });

    expect(screen.getByRole("group", { name: "Opponent 1: Permanents" })).toBeInTheDocument();
    const confirm = () => within(box()).getByRole("button", { name: /^Tap \(\d\/2\)$|2\)$/ });
    expect(confirm()).toBeDisabled();
    act(() => {
      ui().toggleSelectedCard(20);
      ui().toggleSelectedCard(21);
    });
    await userEvent.click(confirm());
    expect(dispatch).toHaveBeenCalledExactlyOnceWith({ type: "SelectCards", data: { cards: [20, 21] } });
  });

  it("never opens the classic board's window for the targets of an attack", async () => {
    const seat = (data: number): AttackTarget => ({ type: "Player", data });
    open(TABLE.inPhase("DeclareAttackers").declareAttackers({
      player: 0, valid_attacker_ids: [10, 11], valid_attack_targets: [seat(1), seat(2), seat(3)],
    }).build(DERIVED));

    await userEvent.click(button("Attack with everything"));
    await userEvent.click(button("Confirm attack"));

    expect(screen.queryByRole("dialog")).toBeNull();
    expect(sent()).toEqual([{ type: "DeclareAttackers", data: { attacks: [[10, seat(1)], [11, seat(1)]] } }]);
  });
});

describe("a prompt in the box", () => {
  it("keeps what is picked in it when the view changes and changes back", async () => {
    const dispatch = vi.fn<GameStore["dispatch"]>(async () => []);
    open(SEARCH, { dispatch });
    await userEvent.click(button("Harrow"));
    const confirm = () => screen.getByRole("button", { name: /^Confirm/ });

    for (const view of ["classic", "table"] as const) {
      act(() => usePreferencesStore.getState().setSoloView(view));
      expect(confirm(), view).toBeEnabled();
      expect(screen.getAllByRole("button", { name: /Harrow/ }), view).toHaveLength(1);
    }
    expect(box()).toContainElement(confirm());
    await userEvent.click(confirm());
    const answers = [...sent(), ...dispatch.mock.calls.map(([action]) => action)];
    expect(answers).toEqual([{ type: "SelectCards", data: { cards: [71] } }]);
  });

  it("does not hand its answer on: the second click of a double click does nothing to what comes next", () => {
    const click = (element: Element, detail: number) => {
      fireEvent.pointerDown(element);
      fireEvent.click(element, { detail });
    };
    open(SEARCH);
    click(button("Cultivate"), 1);
    const confirm = () => button(/^Confirm/);
    expect(confirm()).toBeEnabled();
    click(confirm(), 1);
    const answered = sent().length;

    next(PRIORITY);
    click(button("End turn"), 2);
    click(button("Go to End Step"), 2);
    expect(sent()).toHaveLength(answered);
    click(button("Go to End Step"), 1);
    expect(sent().at(-1)).toEqual({ type: "PassPriority" });

    next(SEARCH);
    click(button(/Harrow/), 2);
    expect(confirm()).toBeDisabled();
    // Quick clicks on one question are the player's own: chosen, and taken back.
    click(button(/Harrow/), 1);
    expect(confirm()).toBeEnabled();
    click(button(/Harrow/), 2);
    expect(confirm()).toBeDisabled();
  });

  it("keeps the focus after a click, unlike the table's own buttons", async () => {
    open(asks({ type: "PayAmountChoice", data: { player: 0, resource: { type: "Energy" }, min: 0, max: 9, source_id: 10 } }));
    const pay = button(/^Pay/);
    await userEvent.click(pay);
    expect(pay).toHaveFocus();
  });
});

describe("a key that is held on a button of the box", () => {
  it("presses it once", () => {
    open(PRIORITY);
    const press = (repeat: boolean) => {
      const event = createEvent.keyDown(button("End turn"), { key: "Enter", repeat });
      fireEvent(button("End turn"), event);
      return event.defaultPrevented;
    };
    expect(press(false)).toBe(false);
    expect(press(true)).toBe(true);
  });
});
