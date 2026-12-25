import { act, cleanup, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { GameLogEntry, LogBoundary, LogImportance, LogSegment, PlayerId } from "../../../adapter/types";
import { useGameStore } from "../../../stores/gameStore";
import { useMultiplayerStore } from "../../../stores/multiplayerStore";
import { useUiStore } from "../../../stores/uiStore";
import { gameObjectFactory } from "../../../test/factories/gameObjectFactory";
import { gameStateFactory } from "../../../test/factories/gameStateFactory";
import { setGameStoreForTest } from "../../../test/helpers/gameStoreHelpers";
import { TableLog } from "../TableLog";

const text = (value: string): LogSegment => ({ type: "Text", value });
const player = (player_id: PlayerId): LogSegment => ({ type: "PlayerName", value: { name: "Kenrith", player_id } });
const card = (object_id: number, name: string): LogSegment => ({ type: "CardName", value: { object_id, name } });

let seq = 0;
function entry(segments: LogSegment[], { importance = "Essential", boundary = "None", turn = 1 }: { importance?: LogImportance; boundary?: LogBoundary; turn?: number } = {}): GameLogEntry {
  seq += 1;
  return {
    seq, turn, phase: "PreCombatMain", category: boundary === "Turn" ? "Turn" : "Stack", segments,
    presentation: { importance, tone: "Neutral", boundary, visibility: "Public" },
  };
}
const turnOf = (seat: PlayerId, turn: number) =>
  entry([text("Turn "), { type: "Number", value: turn }, text(" — "), player(seat)], { boundary: "Turn", importance: "Context", turn });
const step = (turn: number) => entry([text("Upkeep")], { boundary: "Phase", importance: "Context", turn });

function show(logHistory: GameLogEntry[]) {
  setGameStoreForTest({
    gameState: gameStateFactory.withPlayers(0, 1, 2, 3)
      .withObjects(gameObjectFactory.instant().named("Opt").withId(7).build({ zone: "Graveyard" })).priority(0).build(),
    gameMode: "ai", soloPractice: true, logHistory,
  });
  return render(<TableLog />);
}
const log = () => screen.getByRole("region", { name: "Log" });
/** Turns and lines in their order on screen. */
const rows = () => [...log().querySelectorAll("h3, li")].map((row) =>
  row.tagName === "H3" ? `# ${row.textContent}` : [...row.children].map((cell) => cell.textContent).join(" | "));

beforeEach(() => act(() => useMultiplayerStore.setState({ activePlayerId: 0, isSpectator: false, playerNames: new Map() })));
afterEach(() => {
  cleanup();
  act(() => {
    useGameStore.getState().reset();
    useGameStore.setState({ logHistory: [] });
    useUiStore.setState(useUiStore.getInitialState(), true);
  });
});

describe("the log of the table view", () => {
  it("is newest first, says who and what, and has each turn's line above its entries", () => {
    show([
      entry([text("Game started")]),
      turnOf(0, 1), step(1),
      entry([card(9, "Bear"), text(" deals 2 damage to "), player(0)]),
      entry([player(0), text(" plays "), card(7, "Opt")]),
      entry([player(0), text(" draws a card")]),
      turnOf(1, 2), step(2),
      entry([player(1), text(" casts "), card(8, "Swords to Plowshares"), text(" on "), player(0)], { turn: 2 }),
      entry([card(7, "Opt"), text(" resolves")], { turn: 2 }),
    ]);

    expect(rows()).toEqual([
      "# Opponent 1's turn",
      " | Opt resolves",
      "Opp. 1 | casts Swords to Plowshares on you",
      "# Your turn",
      "You | draws a card",
      "You | plays Opt",
      " | Bear deals 2 damage to you",
      " | Game started",
    ]);
  });

  it("leaves out turns in which nothing happened, steps, and what is only a detail", () => {
    show([
      turnOf(1, 2), step(2),
      turnOf(2, 3), entry([player(2), text(" draws a card")]), entry([text("Priority passes")], { importance: "Diagnostic" }),
      turnOf(3, 4),
    ]);
    expect(rows()).toEqual(["# Opponent 2's turn", "Opp. 2 | draws a card"]);
  });

  it("keeps a sentence whole that a name begins in another way", () => {
    show([entry([player(1), text("'s speed changes from 1 to 2")])]);
    expect(rows()).toEqual([" | Opponent 1's speed changes from 1 to 2"]);
  });

  it("shows a card in the preview when its name is pointed at or pressed, by name when the card is gone", async () => {
    show([turnOf(0, 1), entry([player(0), text(" plays "), card(7, "Opt")]), entry([player(0), text(" loses "), card(99, "Beast")])]);

    await userEvent.hover(within(log()).getByRole("button", { name: "Opt" }));
    await vi.waitFor(() => expect(useUiStore.getState().inspectedObjectId).toBe(7));
    await userEvent.hover(within(log()).getByRole("button", { name: "Beast" }));
    await vi.waitFor(() => expect(useUiStore.getState().inspectedCardName).toBe("Beast"));

    await userEvent.click(within(log()).getByRole("button", { name: "Opt" }));
    await userEvent.unhover(within(log()).getByRole("button", { name: "Opt" }));
    expect(useUiStore.getState().inspectedObjectId).toBe(7);
  });

  it("draws a long log in parts", async () => {
    show([turnOf(0, 1), ...Array.from({ length: 450 }, (_, index) => entry([player(0), text(` does ${index}`)]))]);
    expect(log().querySelectorAll("li")).toHaveLength(200);
    expect(rows().slice(0, 2)).toEqual(["# Your turn", "You | does 449"]);

    await userEvent.click(within(log()).getByRole("button", { name: "Show older entries" }));
    await userEvent.click(within(log()).getByRole("button", { name: "Show older entries" }));
    expect(log().querySelectorAll("li")).toHaveLength(450);
    expect(within(log()).queryByRole("button")).toBeNull();
  });

  it("says so while nothing has happened", () => {
    show([]);
    expect(log()).toHaveTextContent("Nothing has happened yet.");
  });
});
