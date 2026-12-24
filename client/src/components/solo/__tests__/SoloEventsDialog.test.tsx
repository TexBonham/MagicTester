import { act, cleanup, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MotionGlobalConfig } from "framer-motion";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { MemoryRouter } from "react-router";

import type { ScheduledEventsView, ScheduledEventView } from "../../../adapter/types";
import { useGameStore } from "../../../stores/gameStore";
import { gameStateFactory } from "../../../test/factories/gameStateFactory";
import { setGameStoreForTest } from "../../../test/helpers/gameStoreHelpers";
import { SoloToolbar } from "../SoloToolbar";

const WIPE: ScheduledEventView = {
  after_turn: 7, card_name: "Wrath of God", aim: "BestTarget", status: { type: "Waiting" },
};
const REMOVAL: ScheduledEventView = {
  after_turn: 4, card_name: "Swords to Plowshares", aim: "Commander", status: { type: "Retrying" },
};

/** A game in round 5 of a four-player table: the app's own turn number counts every player's turns. */
function board(scheduled_events?: ScheduledEventsView) {
  return gameStateFactory.withPlayers(0, 1, 2, 3).onTurn(17).priority(0)
    .build({ derived: scheduled_events ? { scheduled_events } : {} });
}

function openMenu(events?: ScheduledEventsView) {
  setGameStoreForTest({ soloPractice: true, gameState: board(events) });
  render(<MemoryRouter><SoloToolbar /></MemoryRouter>);
  return userEvent.click(screen.getByRole("button", { name: "Solo" }));
}

async function openEvents(events: ScheduledEventsView) {
  await openMenu(events);
  await userEvent.click(screen.getByRole("menuitem", { name: "Events" }));
  return screen.getByRole("dialog", { name: "Events" });
}

const rows = (dialog: HTMLElement) => within(dialog).getAllByRole("listitem").map((row) => row.textContent);

beforeEach(() => { MotionGlobalConfig.skipAnimations = true; });
afterEach(() => {
  MotionGlobalConfig.skipAnimations = false;
  cleanup();
  act(() => useGameStore.getState().reset());
});

describe("the events of a running solo game", () => {
  it("are not in the Solo menu of a game without events", async () => {
    await openMenu();

    expect(screen.getAllByRole("menuitem").map((item) => item.textContent)).toEqual(["New shuffle", "This card is wrong"]);
  });

  it("are listed as the engine reports them, under the player's own turn number", async () => {
    const dialog = await openEvents({
      own_turn: 5,
      events: [WIPE, REMOVAL, { ...WIPE, after_turn: 8, card_name: "Naturalize", status: { type: "Played", turn: 9 } }],
    });

    expect(within(dialog).getByText("Your latest turn: 5")).toBeInTheDocument();
    expect(rows(dialog)).toEqual([
      "After your turn 7: Wrath of GodWaiting",
      "After your turn 4: Swords to PlowsharesCouldn't be cast yet, tries again",
      "After your turn 8: NaturalizeCast after your turn 9",
    ]);
  });

  it("name the spell that a counterspell answers", async () => {
    const counter: ScheduledEventView = {
      after_turn: 7, card_name: "Counterspell", aim: "Commander", timing: "InResponse", status: { type: "Waiting" },
    };
    const dialog = await openEvents({
      own_turn: 8,
      events: [
        counter,
        { ...counter, after_turn: 0, aim: "BestTarget", status: { type: "Played", turn: 2 } },
        { ...counter, after_turn: 0 },
      ],
    });

    expect(rows(dialog)).toEqual([
      "After your turn 7: Counterspell on your commanderWaiting",
      "From the start: Counterspell on your next spellCast in answer to your spell (your turn 2)",
      "From the start: Counterspell on your commanderWaiting",
    ]);
  });

  it("follow the game while the list is open", async () => {
    const dialog = await openEvents({ own_turn: 7, events: [WIPE] });
    expect(rows(dialog)).toEqual(["After your turn 7: Wrath of GodWaiting"]);

    act(() => useGameStore.setState({
      gameState: board({ own_turn: 8, events: [{ ...WIPE, status: { type: "Played", turn: 7 } }] }),
    }));

    expect(within(dialog).getByText("Your latest turn: 8")).toBeInTheDocument();
    expect(rows(dialog)).toEqual(["After your turn 7: Wrath of GodCast after your turn 7"]);
  });

  it("name no turn of the player's before the first one, when an opponent began", async () => {
    const dialog = await openEvents({ own_turn: 0, events: [WIPE] });

    expect(within(dialog).getByText("Your first turn is still to come")).toBeInTheDocument();
    expect(within(dialog).queryByText(/latest turn/)).toBeNull();
  });

  it("close, and leave the focus on the Solo button", async () => {
    const dialog = await openEvents({ own_turn: 5, events: [WIPE] });

    await userEvent.click(within(dialog).getByRole("button", { name: "Close Events" }));

    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(screen.getByRole("button", { name: "Solo" })).toHaveFocus();
  });
});
