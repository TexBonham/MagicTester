/** The page of a solo game draws the table view or the classic board, one at a time, and a change loses nothing. */
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter, Route, Routes } from "react-router";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { AttackTarget, GameState } from "../../adapter/types";
import type { WsAdapterEvent } from "../../adapter/ws-adapter";
import { dispatchAction } from "../../game/dispatch";
import { useGameStore } from "../../stores/gameStore";
import { useMultiplayerStore } from "../../stores/multiplayerStore";
import { usePreferencesStore } from "../../stores/preferencesStore";
import { useUiStore } from "../../stores/uiStore";
import { buildEngineAdapterMock } from "../../test/factories/engineAdapterFactory";
import { gameObjectFactory } from "../../test/factories/gameObjectFactory";
import { gameStateFactory } from "../../test/factories/gameStateFactory";
import { setGameStoreForTest } from "../../test/helpers/gameStoreHelpers";
import { setWindowSize } from "../../test/helpers/windowSize";
import { GamePage } from "../GamePage";

let tellPage: (event: WsAdapterEvent) => void;
vi.mock("../../providers/GameProvider.tsx", () => ({
  GameProvider: ({ children, onWsEvent }: { children: React.ReactNode; onWsEvent: typeof tellPage }) => {
    tellPage = onWsEvent;
    return <>{children}</>;
  },
}));
vi.mock("../../game/dispatch.ts", async (original) => ({
  ...await original<typeof import("../../game/dispatch")>(),
  dispatchAction: vi.fn(async () => undefined),
}));
vi.mock("../../audio/useAudioContext.ts", () => ({ useAudioContext: () => undefined }));
vi.mock("../../hooks/useGameplayPreferencesSync.ts", () => ({ useGameplayPreferencesSync: () => undefined }));
vi.mock("../../hooks/useCardDataMeta.ts", () => ({ useCardDataMeta: () => null, formatRelativeDate: () => "" }));
vi.mock("../../components/board/BattlefieldBackground.tsx", () => ({ BattlefieldBackground: () => <div data-testid="background" /> }));

const creature = (id: number, name: string, owner = 0) =>
  gameObjectFactory.creature(2, 2).named(name).ownedBy(owner).withId(id).build({ entered_battlefield_turn: 0 });
const TABLE = gameStateFactory
  .withPlayers({ id: 0, hand: [90] }, 1, 2, 3)
  .withObjects(
    creature(10, "Bear"), creature(11, "Boar"), creature(12, "Badger"), creature(20, "Wolf", 1),
    gameObjectFactory.instant().named("Opt").ownedBy(0).withId(90).inHand().build(),
  )
  .onTurn(5)
  .activePlayer(0);
const DERIVED = { derived: { turn: { owner: { type: "Individual", data: 0 } } } } as const;
const PRIORITY = TABLE.inPhase("PreCombatMain").priority(0).build(DERIVED);
const seat = (id: number): AttackTarget => ({ type: "Player", data: id });
const ATTACK = TABLE.inPhase("DeclareAttackers").declareAttackers({
  player: 0, valid_attacker_ids: [10, 11, 12], valid_attack_targets: [seat(1), seat(2), seat(3)],
}).build(DERIVED);

function open(gameState: GameState, { soloPractice = true } = {}) {
  setGameStoreForTest({ gameId: "g", gameMode: "ai", gameState, soloPractice });
  return render(
    <MemoryRouter initialEntries={["/game/g?mode=ai&difficulty=Passive&format=Commander&players=4&match=bo1"]}>
      <Routes>
        <Route path="/game/:id" element={<GamePage />} />
      </Routes>
    </MemoryRouter>,
  );
}
const show = (view: "table" | "classic") => act(() => usePreferencesStore.getState().setSoloView(view));
const onScreen = () => ({
  table: screen.queryAllByTestId("table-view").length,
  classic: document.querySelectorAll("[data-board-grid]").length,
});
const ui = () => useUiStore.getState();
const actionPanels = () => document.querySelectorAll("[data-action-button-panel], [data-table-decision]").length;

let restoreWindow: () => void;
beforeEach(() => {
  restoreWindow = setWindowSize(1536, 864);
  localStorage.clear();
  act(() => {
    useMultiplayerStore.setState({ activePlayerId: 0, isSpectator: false });
    usePreferencesStore.setState({
      animationSpeedMultiplier: 1, dismissedFlowHelpNudge: true, dismissedSandboxToolsNudge: true, dismissedReportCardNudge: true,
    });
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

describe("one view at a time", () => {
  it("draws the table for a solo game, and nothing of the classic board", () => {
    open(PRIORITY);

    expect(onScreen()).toEqual({ table: 1, classic: 0 });
    for (const part of [
      "[data-testid=background]", "[data-flex-zone]", "[data-game-log-panel]", "[data-card-preview]", "[data-permanent-card]", "[data-hand-card]",
    ]) expect(document.querySelectorAll(part), part).toHaveLength(0);
  });

  it("draws the classic board when the player prefers it, in a small window, and for every other game", () => {
    show("classic");
    open(PRIORITY);
    expect(onScreen()).toEqual({ table: 0, classic: 1 });
    cleanup();

    show("table");
    act(() => { setWindowSize(1100, 800); });
    open(PRIORITY);
    expect(onScreen()).toEqual({ table: 0, classic: 1 });
    cleanup();

    act(() => { setWindowSize(1536, 864); });
    open(PRIORITY, { soloPractice: false });
    expect(onScreen()).toEqual({ table: 0, classic: 1 });
  });

  it("has every seat and every id once in each view", () => {
    open(PRIORITY);
    for (const view of ["table", "classic", "table"] as const) {
      show(view);
      expect(onScreen()).toEqual({ table: view === "table" ? 1 : 0, classic: view === "classic" ? 1 : 0 });
      expect(document.querySelectorAll("[data-player-hud='0']"), view).toHaveLength(1);
      const ids = [...document.querySelectorAll("[id]")].map(({ id }) => id);
      expect(new Set(ids).size, view).toBe(ids.length);
    }
  });

  it("has one owner of the attack in each view", () => {
    open(ATTACK);
    for (const view of ["table", "classic", "table"] as const) {
      show(view);
      expect(actionPanels(), view).toBe(1);
      expect(ui().combatMode, view).toBe("attackers");
    }
  });

  it("puts the game menu among the tools of the table, and in the corner of the classic board", () => {
    open(PRIORITY);
    const menu = () => screen.getByRole("button", { name: "Game menu" });
    expect(screen.getByRole("region", { name: "Your decision" })).toContainElement(menu());

    show("classic");

    expect(menu().closest("[data-game-menu-anchor]")).toHaveClass("fixed");
  });

  it("says so while the game is still loading, with the menu in reach", () => {
    open(PRIORITY);
    act(() => useGameStore.setState({ gameState: null, waitingFor: null }));

    expect(onScreen().table).toBe(1);
    expect(screen.getByText("Waiting for game...")).toBeInTheDocument();
    expect(screen.queryByText("life")).toBeNull();
    expect(screen.getByRole("button", { name: "Game menu" })).toBeInTheDocument();
  });

  it("keeps the opening hand's window over the table", () => {
    open(TABLE.waitingFor({
      type: "MulliganDecision",
      data: { pending: [{ player: 0, mulligan_count: 0, phase: { type: "Declare" } }], free_first_mulligan: true },
    }).build());

    expect(onScreen().table).toBe(1);
    expect(screen.getByRole("dialog", { name: "Review your opening hand" })).toBeInTheDocument();
  });
});

describe("a change of the view", () => {
  it("is one choice in the Solo menu away, and applies at once", async () => {
    open(PRIORITY);
    await userEvent.click(screen.getByRole("button", { name: "Solo" }));
    await userEvent.click(screen.getByRole("menuitem", { name: "Classic board" }));
    expect(onScreen()).toEqual({ table: 0, classic: 1 });

    // The classic board has a chip for each of its layouts; the style sheet, which no test loads, shows one of them.
    await userEvent.click(screen.getAllByRole("button", { name: "Solo" })[0]);
    await userEvent.click(screen.getByRole("menuitem", { name: "Table view" }));
    expect(onScreen()).toEqual({ table: 1, classic: 0 });
  });

  it("keeps the attackers that are picked, and whom they attack", () => {
    open(ATTACK);
    act(() => {
      ui().aimAttackers([10, 12], seat(2));
      ui().setAttackAim(seat(2));
    });

    for (const view of ["classic", "table"] as const) {
      show(view);
      expect(ui().selectedAttackers, view).toEqual([10, 12]);
      expect([...ui().attackTargetAssignments], view).toEqual([[10, seat(2)], [12, seat(2)]]);
      expect(ui().attackAim, view).toEqual(seat(2));
      expect(screen.getByRole("button", { name: view === "table" ? "Confirm attack" : "Confirm Attackers (2)" })).toBeEnabled();
    }
    expect(dispatchAction).not.toHaveBeenCalled();
  });

  it("keeps the attackers when the window becomes too small for the table", () => {
    open(ATTACK);
    act(() => ui().aimAttackers([11], seat(1)));

    act(() => { setWindowSize(1100, 800); });

    expect(onScreen()).toEqual({ table: 0, classic: 1 });
    expect(ui().selectedAttackers).toEqual([11]);
  });

  it("keeps the blocks that are staged, and they can still be sent", () => {
    open(TABLE.inPhase("DeclareBlockers").activePlayer(1).waitingFor({
      type: "DeclareBlockers",
      data: { player: 0, valid_blocker_ids: [10, 11], valid_block_targets: { 10: [20], 11: [20] }, block_draft_rooms: { 10: [1, 0], 11: [1, 0] } },
    }).build(DERIVED));
    act(() => ui().combatClickHandler!(10));
    act(() => ui().combatClickHandler!(20));
    act(() => ui().combatClickHandler!(11));
    const staged = () => ({ blocks: [...ui().blockerAssignments].map(([id, on]) => [id, [...on]]), pending: ui().pendingBlocker });
    expect(staged()).toEqual({ blocks: [[10, [20]]], pending: 11 });

    for (const view of ["classic", "table"] as const) {
      show(view);
      expect(staged(), view).toEqual({ blocks: [[10, [20]]], pending: 11 });
    }
    fireEvent.click(screen.getByRole("button", { name: "Confirm blocks" }));

    expect(dispatchAction).toHaveBeenCalledExactlyOnceWith({ type: "DeclareBlockers", data: { assignments: [[10, 20]] } });
  });

  it("keeps the cards that are picked for a choice of several", () => {
    open(TABLE.waitingFor({
      type: "WardSacrificeChoice",
      data: { player: 0, permanents: [10, 11, 12], count: 2 },
    } as unknown as GameState["waiting_for"]).build(DERIVED));
    act(() => ui().toggleSelectedCard(10));

    show("classic");
    show("table");

    expect(ui().selectedCardIds).toEqual([10]);
  });

  it("keeps a payment open, with what was entered for it", () => {
    open(TABLE.payAmountChoice({ player: 0, max: 9, source_id: 10 }).build(DERIVED));
    const amount = () => screen.getByRole<HTMLInputElement>("spinbutton");
    fireEvent.change(amount(), { target: { value: "7" } });

    show("classic");
    expect(amount()).toHaveValue("7");
    show("table");
    expect(amount()).toHaveValue("7");
    expect(dispatchAction).not.toHaveBeenCalled();
  });

  it("does not carry the picks of one decision over to another that comes with it", () => {
    open(ATTACK);
    act(() => ui().aimAttackers([10], seat(1)));

    act(() => {
      useGameStore.setState({ gameState: PRIORITY, waitingFor: PRIORITY.waiting_for });
      usePreferencesStore.getState().setSoloView("classic");
    });

    expect(ui().selectedAttackers).toEqual([]);
  });

  it("stops the animations in the table only, and leaves the player's setting alone", () => {
    const speed = () => usePreferencesStore.getState().animationSpeedMultiplier;
    open(PRIORITY);
    expect(speed()).toBe(0);
    expect(JSON.parse(localStorage.getItem("phase-preferences")!).state.animationSpeedMultiplier).toBe(1);

    show("classic");
    expect(speed()).toBe(1);

    show("table");
    expect(speed()).toBe(0);
    cleanup();
    expect(speed()).toBe(1);
  });

  it("overwrites nothing that another tab saved, when it starts, changes with the window, and ends", () => {
    const saved = JSON.stringify({
      version: 43, state: { animationSpeedMultiplier: 0.25, cardSize: "large", soloView: "classic" },
    });
    localStorage.setItem("phase-preferences", saved);
    open(PRIORITY);
    expect(onScreen().table).toBe(1);

    act(() => { setWindowSize(1100, 800); });
    expect(onScreen().table).toBe(0);
    act(() => { setWindowSize(1536, 864); });
    expect(onScreen().table).toBe(1);
    cleanup();

    expect(localStorage.getItem("phase-preferences")).toBe(saved);
  });

  it("leaves no log and no layout editing of the classic board behind", () => {
    show("classic");
    open(PRIORITY);
    expect(ui().logPanelOpen).toBe(true);

    show("table");
    expect(ui().logPanelOpen).toBe(false);
    act(() => ui().setFlexEditMode(true));
    expect(ui().flexEditMode).toBe(false);

    show("classic");
    expect(ui().logPanelOpen).toBe(true);
  });
});

describe("the page behind the table", () => {
  it("offers to show the opponents' hands only on the classic board, which has a place for them", async () => {
    const setDebugHandReveal = vi.fn(async () => undefined);
    open(PRIORITY);
    act(() => useGameStore.setState({ adapter: Object.assign(buildEngineAdapterMock(PRIORITY), { setDebugHandReveal }) }));
    const offer = async () => {
      await userEvent.click(screen.getByRole("button", { name: "Game menu" }));
      return screen.queryByText("Show AI Hand");
    };
    expect(await offer()).toBeNull();
    expect(screen.getByText("Settings")).toBeInTheDocument();
    await userEvent.keyboard("{Escape}");

    show("classic");
    await userEvent.click((await offer())!);
    expect(setDebugHandReveal).toHaveBeenLastCalledWith(true);

    // The table shows no hand but the player's own, so nothing is asked of the engine there.
    show("table");
    expect(setDebugHandReveal).toHaveBeenLastCalledWith(false);
  });

  it("offers nothing in the right-click menu that belongs to the classic board", async () => {
    open(PRIORITY);
    fireEvent.contextMenu(screen.getByTestId("table-view"));

    const items = within(await screen.findByRole("menu")).getAllByRole("menuitem").map((item) => item.textContent);
    expect(items).toEqual(["Debug log`", "Report a card problem"]);
  });

  // The rail's measuring looks at the whole board after every change of it, which the table must not pay for.
  it("measures nothing of the classic board", () => {
    open(PRIORITY);
    const column = document.querySelector<HTMLElement>("[data-game-board-column]")!;
    expect(column.style.getPropertyValue("--corner-hand-reserve")).toBe("");
    const mutations = vi.spyOn(MutationObserver.prototype, "observe");

    act(() => usePreferencesStore.setState({ cardSize: "large" }));
    show("classic");
    const watchedByClassic = mutations.mock.calls.length;
    expect(watchedByClassic).toBeGreaterThan(0);
    expect(column.style.getPropertyValue("--corner-hand-reserve")).not.toBe("");

    mutations.mockClear();
    show("table");
    expect(column.style.getPropertyValue("--corner-hand-reserve")).toBe("");
    expect(mutations.mock.calls.filter(([target]) => target === column)).toEqual([]);
  });

  it("lets Enter and Space on a button press that button only", () => {
    open(PRIORITY);
    const line = screen.getByRole("button", { name: /^Opponent 1, / });
    const heard = vi.fn();
    window.addEventListener("keydown", heard);

    fireEvent.keyDown(line, { key: "Enter" });
    fireEvent.keyDown(line, { key: " " });
    expect(heard).not.toHaveBeenCalled();
    fireEvent.keyDown(line, { key: "z" });
    expect(heard).toHaveBeenCalledOnce();

    window.removeEventListener("keydown", heard);
  });

  it("presses a button once for as long as Enter is held on it", () => {
    open(PRIORITY);
    const line = screen.getByRole("button", { name: /^Opponent 1, / });

    // The browser presses the button for every keydown that nobody stops.
    expect(fireEvent.keyDown(line, { key: "Enter" })).toBe(true);
    expect(fireEvent.keyDown(line, { key: "Enter", repeat: true })).toBe(false);
  });

  it("does not give a button the focus for a click, so that Space goes on passing", () => {
    open(PRIORITY);
    const line = screen.getByRole("button", { name: /^Opponent 1, / });

    act(() => screen.getByRole("button", { name: "Solo" }).focus());
    expect(fireEvent.mouseDown(line)).toBe(false);
    expect(document.body).toHaveFocus();
    expect(fireEvent.mouseDown(screen.getByTestId("table-view"))).toBe(true);
  });

  // React passes the events of a dialog on to the part of the page that opened it, wherever the dialog is drawn.
  it("leaves the focus in a dialog that was opened from the table, so that Enter there doesn't end the turn", async () => {
    const user = userEvent.setup();
    open(PRIORITY);
    await user.click(screen.getByRole("button", { name: "Solo" }));
    await user.click(screen.getByRole("menuitem", { name: "New shuffle" }));
    const cancel = within(screen.getByRole("alertdialog")).getByRole("button", { name: "Cancel" });

    await user.pointer({ keys: "[MouseLeft>]", target: cancel });
    expect(cancel).toHaveFocus();
    await user.keyboard("{Enter}");

    expect(dispatchAction).not.toHaveBeenCalled();
  });
});

describe("a lost connection to the engine", () => {
  it.each<[string, WsAdapterEvent]>([
    ["is being restored", { type: "reconnecting", attempt: 1, maxAttempts: 5 }],
    ["is gone", { type: "reconnectFailed" }],
  ])("that %s: the table makes room for the banner and takes no input, but the menus do", (_, event) => {
    open(PRIORITY);
    const table = screen.getByTestId("table-view");
    const line = screen.getByRole("button", { name: /^Opponent 1, / });
    expect(table.style.paddingTop).toBe("10px");
    expect(table.dataset.density).toBe("full");
    expect(line.closest("[inert]")).toBeNull();

    act(() => tellPage(event));

    expect(table.style.paddingTop).toBe("64px");
    // The rows get what is left of the window.
    expect(table.dataset.density).toBe("low");
    expect(line.closest("[inert]")).not.toBeNull();
    expect(document.querySelector("[data-table-decision]")!.closest("[inert]")).not.toBeNull();
    expect(screen.getByRole("button", { name: "Game menu" }).closest("[inert]")).toBeNull();
    expect(screen.getByRole("button", { name: "Solo" }).closest("[inert]")).toBeNull();
  });

  it("that is back gives everything back", () => {
    open(PRIORITY);
    act(() => tellPage({ type: "reconnecting", attempt: 1, maxAttempts: 5 }));
    act(() => tellPage({ type: "reconnected", inGame: true }));

    expect(screen.getByTestId("table-view").style.paddingTop).toBe("10px");
    expect(screen.getByRole("button", { name: /^Opponent 1, / }).closest("[inert]")).toBeNull();
  });
});
