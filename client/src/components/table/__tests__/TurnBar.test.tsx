import { act, cleanup, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import type { Phase, PhaseStop } from "../../../adapter/types";
import { useGameStore } from "../../../stores/gameStore";
import { useMultiplayerStore } from "../../../stores/multiplayerStore";
import { usePreferencesStore } from "../../../stores/preferencesStore";
import { gameStateFactory } from "../../../test/factories/gameStateFactory";
import { setGameStoreForTest } from "../../../test/helpers/gameStoreHelpers";
import { TurnBar } from "../TurnBar";

const TURN = { owner: { type: "Individual", data: 0 } } as const;
const GAME = gameStateFactory.withPlayers({ id: 0, turns_taken: 9 }, { id: 1, turns_taken: 8 }, 2).onTurn(25);

function show(phase: Phase, activePlayer = 0) {
  setGameStoreForTest({
    gameState: GAME.activePlayer(activePlayer).inPhase(phase).build({ derived: { turn: TURN } }),
    gameMode: "ai",
  });
  return render(<TurnBar />);
}
const bar = () => within(screen.getByRole("navigation", { name: "Turn" }));
const lit = () => bar().getAllByText(/./).filter((step) => step.closest("[aria-current=step]")).map((step) => step.textContent);
const step = (name: string) => bar().getByRole("button", { name: new RegExp(`^${name}\\.`) });
const stops = () => usePreferencesStore.getState().phaseStops;
const setStops = (...phaseStops: PhaseStop[]) => act(() => usePreferencesStore.setState({ phaseStops }));

beforeEach(() => act(() => useMultiplayerStore.setState({ activePlayerId: 0, isSpectator: false })));
afterEach(() => {
  cleanup();
  act(() => {
    useGameStore.getState().reset();
    usePreferencesStore.setState(usePreferencesStore.getInitialState(), true);
  });
});

describe("whose turn it is", () => {
  it("counts the player's own turns, not everyone's", () => {
    show("PreCombatMain");
    expect(bar().getByText("Your turn 9")).toBeInTheDocument();
  });

  it("names the opponent on another player's turn", () => {
    show("Upkeep", 2);
    expect(bar().getByText("Opponent 2's turn")).toBeInTheDocument();
  });

  it("says that the game hasn't begun while the opening hands are chosen", () => {
    setGameStoreForTest({ gameState: GAME.build(), gameMode: "ai" });
    render(<TurnBar />);

    expect(bar().getByText("Before the first turn")).toBeInTheDocument();
    expect(lit()).toEqual([]);
  });
});

describe("day and night", () => {
  it("are shown beside the turn once the game has them", () => {
    show("PreCombatMain");
    expect(bar().queryByRole("img")).toBeNull();

    const withLight = (day_night: "Day" | "Night") => setGameStoreForTest({
      gameState: GAME.inPhase("PreCombatMain").build({ derived: { turn: TURN }, day_night }), gameMode: "ai",
    });
    withLight("Day");
    expect(bar().getByRole("img", { name: "Day" })).toBeInTheDocument();
    withLight("Night");
    expect(bar().getByRole("img", { name: "Night" })).toBeInTheDocument();
  });
});

describe("the steps", () => {
  it("are nine, in the order of a turn", () => {
    show("PreCombatMain");
    expect(bar().getAllByRole("listitem").map((item) => item.textContent)).toEqual([
      "Untap", "Upkeep", "Draw", "Main 1", "Attack", "Block", "Damage", "Main 2", "End",
    ]);
  });

  it.each([
    ["Untap", "Untap"], ["Upkeep", "Upkeep"], ["Draw", "Draw"], ["PreCombatMain", "Main 1"], ["BeginCombat", "Attack"],
    ["DeclareAttackers", "Attack"], ["DeclareBlockers", "Block"], ["CombatDamage", "Damage"], ["EndCombat", "Damage"],
    ["PostCombatMain", "Main 2"], ["End", "End"], ["Cleanup", "End"],
  ] as const)("in %s, %s is lit", (phase, name) => {
    show(phase);
    expect(lit()).toEqual([name]);
  });

  it("offer no stop in the untap step, where nobody can do anything", () => {
    show("Upkeep");
    expect(bar().queryByRole("button", { name: /^Untap/ })).toBeNull();
    expect(bar().getAllByRole("button")).toHaveLength(8);
  });
});

describe("a click on a step", () => {
  it("cycles its stop, which a dot and the button's name show", async () => {
    show("PreCombatMain");
    const dot = () => step("Draw").querySelector("[data-stop-dot]");
    expect(step("Draw")).toHaveAccessibleName("Draw. No stop set. Click to stop here.");
    expect(step("Draw")).toHaveAttribute("aria-pressed", "false");
    expect(dot()).toBeNull();

    await userEvent.click(step("Draw"));
    expect(stops()).toEqual([{ phase: "Draw", scope: "AllTurns" }]);
    expect(step("Draw")).toHaveAccessibleName("Draw. Stops on every turn.");
    expect(step("Draw")).toHaveAttribute("aria-pressed", "true");
    expect(dot()).not.toBeNull();

    await userEvent.click(step("Draw"));
    expect(step("Draw")).toHaveAccessibleName("Draw. Stops only on your turns.");
    await userEvent.click(step("Draw"));
    expect(step("Draw")).toHaveAccessibleName("Draw. Stops only on opponents' turns.");

    await userEvent.click(step("Draw"));
    expect(stops()).toEqual([]);
    expect(dot()).toBeNull();
  });

  it.each([
    ["Attack", "DeclareAttackers"], ["Block", "DeclareBlockers"], ["Damage", "CombatDamage"], ["End", "End"],
  ] as const)("%s sets the stop in the step %s", async (name, phase) => {
    show("PreCombatMain");
    await userEvent.click(step(name));
    expect(stops()).toEqual([{ phase, scope: "AllTurns" }]);
  });

  // The classic board has a tile for each of the engine's steps: a stop that was set there must not stay hidden here.
  it("are plain names for who only watches: they stop nothing there, and jump nowhere", () => {
    setStops({ phase: "DeclareAttackers", scope: "AllTurns" });
    show("DeclareAttackers");
    expect(bar().getAllByRole("button")).toHaveLength(8);

    act(() => useGameStore.setState({ gameMode: "spectate" }));
    expect(bar().queryByRole("button")).toBeNull();
    expect(bar().getAllByRole("listitem").map((item) => item.textContent)).toEqual([
      "Untap", "Upkeep", "Draw", "Main 1", "Attack", "Block", "Damage", "Main 2", "End",
    ]);
    expect(lit()).toEqual(["Attack"]);
    expect(document.querySelector("[data-stop-dot]")).toBeNull();
  });

  it("shows and takes away a stop that was set on the classic board in the other half of a step", async () => {
    setStops({ phase: "BeginCombat", scope: "OpponentsTurns" });
    show("PreCombatMain");
    expect(step("Attack")).toHaveAccessibleName("Attack. Stops only on opponents' turns.");

    await userEvent.click(step("Attack"));

    expect(stops()).toEqual([]);
  });
});
