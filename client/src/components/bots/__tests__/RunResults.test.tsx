import { act, cleanup, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router";
import { afterEach, describe, expect, it } from "vitest";

import type { RunChange, RunComparison, RunResults as Results, RunSummary } from "../../../services/botRuns";
import { SUMMARY, runComparison, runGames, runHeader, runResults } from "../../../test/helpers/fakeBotLab";
import { RunResults } from "../RunResults";

afterEach(cleanup);

const HUNDRED = { games: 100, finished: 100, counted: 100, typical_win: 11 };
const PLAIN = runResults(runHeader({ ...HUNDRED, id: "1-1", started: "2026-12-24T09:00:00Z" }));
const WIPE = { after_turn: 6, card: "Wrath of God", aim: "BestTarget" } as const;
const WIPED = runResults(runHeader({ ...HUNDRED, id: "1-2", typical_win: 13, events: [WIPE] }), {
  ...SUMMARY, won: 95, no_win: 2, lost_to_own_cards: 3, typical_win: 13, average_win: { value: 13.3, margin: 0.5 },
  won_by_turn: SUMMARY.won_by_turn.map((won) => Math.max(0, won - 2)),
  ways: [{ reason: "LifeTotal", card: null, games: 95 }],
});
const COSTS = runComparison();

function show(runs: Results[], comparison: RunComparison | null = null, build = PLAIN.header.build) {
  const view = (shown: Results[]) => (
    <MemoryRouter>
      <RunResults runs={shown} comparison={comparison} build={build} />
    </MemoryRouter>
  );
  const { rerender } = render(view(runs));
  return (shown: Results[]) => rerender(view(shown));
}
const summaryWith = (changes: Partial<RunSummary>, header = {}) =>
  runResults({ ...PLAIN.header, ...header }, { ...SUMMARY, ...changes });

const tile = (label: string | RegExp) => screen.getByRole("group", { name: label });
const section = (name: string) => screen.getByRole("region", { name });
const rowsOf = (container: HTMLElement) => within(container).getAllByRole("listitem").map((row) => row.textContent);

describe("RunResults — the numbers of one run", () => {
  it("names the deck and what was played", () => {
    show([PLAIN]);

    expect(screen.getByRole("heading", { level: 2, name: "Goblins" })).toBeInTheDocument();
    expect(screen.getByText("100 games")).toBeInTheDocument();
    expect(screen.getByText("1 opponent")).toBeInTheDocument();
  });

  it("shows the typical win, the games won and those lost to its own cards", () => {
    show([PLAIN]);

    // The average takes a game without a win as turn 21, so it is no turn that a player could name.
    expect(tile("Typical win")).toHaveTextContent(/^Typical winTurn 11$/);
    expect(tile("Won by turn 20")).toHaveTextContent("97 of 100");
    expect(tile("Won by turn 20")).toHaveTextContent("Earliest: turn 6");
    expect(tile("Killed by its own cards")).toHaveTextContent("2 of 100");
    expect(screen.getAllByRole("group")).toHaveLength(3 + 2);
  });

  it("says so when there was no win at all", () => {
    show([summaryWith({
      won: 0, no_win: 100, lost_to_own_cards: 0, typical_win: null, earliest_win: null,
      average_win: { value: 21, margin: 0 }, won_by_turn: Array(20).fill(0), ways: [], damage: [],
    }, { typical_win: null })]);

    expect(tile("Typical win")).toHaveTextContent("No win by turn 20");
    expect(tile("Won by turn 20")).toHaveTextContent("0 of 100");
    expect(tile("Won by turn 20")).not.toHaveTextContent("Earliest");
    expect(rowsOf(section("How it won"))).toEqual(["No win by turn 20100"]);
    expect(section("How it won")).not.toHaveTextContent("Most damage");
  });

  it("claims nothing when every game had a problem", () => {
    const none = (state: "Running" | "Done") => summaryWith({
      games: 2, won: 0, no_win: 0, lost_to_own_cards: 0, stalled: [2], crashed: [1], typical_win: null, earliest_win: null,
      average_win: null, won_by_turn: [], ways: [], damage: [], cards: [], turns: [],
    }, { games: 2, finished: 2, counted: 0, typical_win: null, state });
    const update = show([none("Running")]);

    expect(screen.queryByRole("group", { name: "Typical win" })).toBeNull();
    expect(screen.getByText("No game has a result yet.")).toBeInTheDocument();
    update([none("Done")]);
    expect(screen.getByText("No game has a result.")).toBeInTheDocument();
    expect(screen.getByText(/^2 games had a problem and don't count: 1, 2\./)).toBeInTheDocument();
  });

  it("names the games that had a problem, and how to report a card", () => {
    show([summaryWith({ games: 116, stalled: [77], crashed: Array.from({ length: 15 }, (_, i) => i + 1) })]);

    const note = screen.getByText(/^16 games had a problem/);
    expect(note).toHaveTextContent("1, 2, 3, 4, 5, 6, 7, 8, 9, 10 …");
    expect(screen.getByText(/^Is a card behind it\?/)).toHaveTextContent("“This card is wrong”");
  });

  it("marks what a run shows while it goes on", () => {
    const update = show([runResults({ ...PLAIN.header, state: "Running", finished: 60, counted: 60, games: 500 })]);
    expect(screen.getByText("So far")).toBeInTheDocument();
    expect(screen.getByText("60 of 500 games so far")).toBeInTheDocument();

    update([PLAIN]);
    expect(screen.queryByText("So far")).toBeNull();
  });
});

describe("RunResults — the games won by each turn", () => {
  it("gives the shares as numbers too", async () => {
    show([PLAIN]);
    const chart = section("Games won by each turn");
    await userEvent.click(within(chart).getByRole("button", { name: "Show the numbers" }));
    const rows = within(chart).getAllByRole("row");

    expect(rows).toHaveLength(1 + 20);
    expect(rows[11]).toHaveTextContent("1158%");
    expect(rows[20]).toHaveTextContent("2097%");
  });

  it("shows the values of both runs at the turn that is pointed at", async () => {
    show([PLAIN, WIPED], COSTS);
    const chart = section("Games won by each turn");
    const turns = chart.querySelectorAll("[data-turn]");
    expect(turns).toHaveLength(20);
    await userEvent.hover(turns[10]);

    const tip = chart.querySelector("[data-chart-tip]")!;
    expect(tip).toHaveTextContent("Turn 11");
    expect(tip).toHaveTextContent("58%No events");
    expect(tip).toHaveTextContent("56%Wrath of God after turn 6");
  });

  it("tells two runs apart by dash and by point, not by color alone", () => {
    show([PLAIN, WIPED], COSTS);
    const lines = [...section("Games won by each turn").querySelectorAll("path[data-run-line]")];

    expect(lines.map((line) => line.getAttribute("stroke-dasharray"))).toEqual([null, expect.any(String)]);
    expect(section("Games won by each turn").querySelectorAll("circle[data-point]")).toHaveLength(20);
    expect(section("Games won by each turn").querySelectorAll("rect[data-point]")).toHaveLength(20);
  });
});

describe("RunResults — how it won, and what was left", () => {
  it("lists the ways to win, then the games without a win", () => {
    show([PLAIN]);

    expect(rowsOf(section("How it won"))).toEqual([
      "Damage or life loss80", "Door to Nothingness14", "Goblin Grenade (damage or life loss)3", "No win by turn 201",
      "Killed by its own cards2",
    ]);
    expect(section("How it won")).toHaveTextContent("Most damage: Krenko, Mob Boss, Goblin Guide, Siege-Gang Commander");
    expect(section("How it won")).not.toHaveTextContent("Mogg Fanatic");
  });

  it("groups the cards that were never played by the reason, most first", () => {
    show([PLAIN]);
    const [held, spent, expensive, nothing, noUse] = within(section("Drawn and never played")).getAllByRole("list");

    expect(held).toHaveAccessibleName("Could have been played");
    expect(rowsOf(held)).toEqual(["Shatterstorm7 of 14", "Goblin Guide2 of 40"]);
    expect(spent).toHaveAccessibleName("The mana went to other cards");
    expect(rowsOf(spent)).toEqual(["Siege-Gang Commander3 of 30", "Shatterstorm2 of 14"]);
    expect(expensive).toHaveAccessibleName("Too expensive");
    expect(rowsOf(expensive)).toEqual(["Siege-Gang Commander6 of 30", "Shatterstorm1 of 14"]);
    expect(nothing).toHaveAccessibleName("Had nothing to answer");
    expect(rowsOf(nothing)).toEqual(["Counterspell17 of 18"]);
    expect(noUse).toHaveAccessibleName("Nothing to use it on");
    expect(rowsOf(noUse)).toEqual(["Counterspell1 of 18"]);
    for (const note of [
      "How often a card was still in hand at the end, or discarded because the hand was full, out of all the times it was drawn.",
      "The bot had the mana and kept it in hand.",
      "The bot could have played it, but spent the mana on something else.",
      "It had no target, or its condition wasn't met.",
    ]) expect(section("Drawn and never played")).toHaveTextContent(note);
  });

  it("doesn't call it a mistake when the game plan kept a card in hand", () => {
    const [blast] = SUMMARY.cards.filter(({ card }) => card === "Goblin Guide");
    show([summaryWith({ cards: [{ ...blast, card: "Trumpet Blast", stuck: { SavedByPlan: 9, TooExpensive: 2 } }] })]);
    const [expensive, saved] = within(section("Drawn and never played")).getAllByRole("list");

    expect(expensive).toHaveAccessibleName("Too expensive");
    expect(saved).toHaveAccessibleName("Saved by the game plan");
    expect(rowsOf(saved)).toEqual(["Trumpet Blast9 of 40"]);
    expect(section("Drawn and never played")).toHaveTextContent("A rule of your plan kept it in hand.");
    expect(section("Drawn and never played")).not.toHaveTextContent("Could have been played");
  });

  it("leaves out a group without cards, and lands", () => {
    show([summaryWith({ cards: SUMMARY.cards.filter(({ card }) => card === "Mountain" || card === "Goblin Guide") })]);
    const lists = within(section("Drawn and never played")).getAllByRole("list");

    expect(lists).toHaveLength(1);
    expect(rowsOf(lists[0])).toEqual(["Goblin Guide2 of 40"]);
    expect(section("Drawn and never played")).not.toHaveTextContent("Nothing to use it on");
    expect(section("All cards")).toHaveTextContent("Mountain");
  });

  it("says so when every card was played", () => {
    const only = (...names: string[]) => [summaryWith({ cards: SUMMARY.cards.filter(({ card }) => names.includes(card)) })];
    const update = show(only("Krenko, Mob Boss"));
    expect(section("Drawn and never played")).toHaveTextContent("No card stayed in hand until the end.");

    // Lands have their own block, but it would be wrong to say that they were all played.
    update(only("Krenko, Mob Boss", "Mountain"));
    expect(section("Drawn and never played")).toHaveTextContent("Only lands stayed in hand until the end.");
  });

  it("shows two turns of lands and mana, and all of them on request", async () => {
    show([PLAIN]);
    // Not every game goes on for so long.
    expect(tile("No land played on turn 5")).toHaveTextContent("26%of the 84 games that came to it");
    expect(tile("Mana left unused on turn 10")).toHaveTextContent("3.0on average in 64 games");
    const lands = section("Lands and mana");
    expect(within(lands).queryByRole("table")).toBeNull();

    await userEvent.click(within(lands).getByRole("button", { name: "Show all turns" }));
    const rows = within(lands).getAllByRole("row");
    expect(rows).toHaveLength(1 + 20);
    expect(within(rows[5]).getAllByRole("cell").map((cell) => cell.textContent)).toEqual(["84", "26%", "20%", "1.5"]);
  });

  it("takes the last turn there was, when no game went on for ten", () => {
    show([summaryWith({ turns: SUMMARY.turns.slice(0, 7) })]);

    expect(tile("Mana left unused on turn 7")).toHaveTextContent("2.1");
  });
});

describe("RunResults — two runs", () => {
  it("names the runs by what differs between them", () => {
    show([PLAIN, WIPED], COSTS);

    expect(screen.getByRole("heading", { level: 2, name: "Goblins" })).toBeInTheDocument();
    const key = screen.getByRole("list", { name: "The two runs" });
    expect(rowsOf(key)).toEqual([expect.stringMatching(/^No events/), expect.stringMatching(/^Wrath of God after turn 6/)]);
  });

  it("tells a run's events only once, when its name already says them all", () => {
    show([PLAIN, WIPED], COSTS);
    expect(screen.queryByText("After your turn 6: Wrath of God")).toBeNull();
    cleanup();

    show([PLAIN, runResults({ ...WIPED.header, events: [WIPE, WIPE, WIPE] })], COSTS);
    expect(screen.getAllByText("After your turn 6: Wrath of God")).toHaveLength(3);
    cleanup();

    show([WIPED, runResults({ ...WIPED.header, id: "2", deck_name: "Elves" })], COSTS);
    expect(screen.getAllByText("After your turn 6: Wrath of God")).toHaveLength(2);
  });

  it("shows the second run under the first, and what the event costs", () => {
    show([PLAIN, WIPED], COSTS);

    expect(tile("Typical win")).toHaveTextContent("Turn 11Wrath of God after turn 6: turn 13");
    expect(tile("What Wrath of God after turn 6 costs")).toHaveTextContent(
      "1.7 turnsgive or take 0.7A game without a win counts as turn 21.",
    );
    expect(tile("Won by turn 20")).toHaveTextContent("97 of 100Wrath of God after turn 6: 95 of 100");
    expect(tile("Killed by its own cards")).toHaveTextContent("2 of 100Wrath of God after turn 6: 3 of 100");
  });

  it("measures each run against its own games that count, and says how many they share", () => {
    const shorter = runResults({ ...WIPED.header, games: 500, finished: 61, counted: 60, state: "Stopped" }, {
      ...WIPED.summary, won: 57, crashed: [7],
    });
    show([PLAIN, shorter], { ...COSTS, games: 59 });

    expect(tile("Won by turn 20")).toHaveTextContent("97 of 100Wrath of God after turn 6: 57 of 60");
    expect(tile("What Wrath of God after turn 6 costs")).toHaveTextContent("From the 59 games that both runs played");
    expect(screen.getByText(/^Wrath of God after turn 6: 1 game had a problem and doesn't count: 7\./)).toBeInTheDocument();
    cleanup();

    show([PLAIN, WIPED], COSTS);
    expect(tile("What Wrath of God after turn 6 costs")).not.toHaveTextContent("both runs played");
  });

  it("says only once how to report a card when both runs had problems", () => {
    show([summaryWith({ crashed: [7] }), runResults(WIPED.header, { ...WIPED.summary, crashed: [7], stalled: [3] })], COSTS);

    expect(screen.getByText("No events: 1 game had a problem and doesn't count: 7.")).toBeInTheDocument();
    expect(screen.getByText("Wrath of God after turn 6: 2 games had a problem and don't count: 3, 7.")).toBeInTheDocument();
    expect(screen.getAllByText(/^Is a card behind it\?/)).toHaveLength(1);
  });

  it.each([
    ["NotClear", { value: 0.4, margin: 0.66 }, "No clear difference", "0.4 turns later, give or take 0.7"],
    ["NotClear", { value: -0.4, margin: 0.66 }, "No clear difference", "0.4 turns sooner, give or take 0.7"],
    ["NotClear", { value: 0, margin: 0 }, "No clear difference", null],
    // What is clear is up to the program.
    ["NotClear", { value: 3, margin: 0.5 }, "No clear difference", "3.0 turns later, give or take 0.5"],
    ["Clear", { value: -2, margin: 0.5 }, "2.0 turns sooner", "give or take 0.5"],
    ["Clear", { value: 0.04, margin: 0.03 }, "<0.1 turns later", "give or take <0.1"],
    ["Clear", { value: 3, margin: null }, "3.0 turns later", "From one game only"],
  ] as const)("puts a difference in words: %s, %o", (turns_difference, turns, value, small) => {
    const other = runResults({ ...WIPED.header, deck_name: "Elves", events: [] });
    // Only a single game has no margin.
    show([PLAIN, other], runComparison({
      games: turns.margin === null ? 1 : 100, turns, turns_difference, change: { cards_in: ["Forest"], cards_out: ["Mountain"], events: "Same" },
    }));
    const difference = tile("Difference");

    expect(difference).toHaveTextContent(value);
    expect(difference).toHaveTextContent("Elves against Goblins");
    expect(difference).toHaveTextContent("A game without a win counts as turn 21.");
    if (small) expect(difference).toHaveTextContent(small);
    else expect(difference).not.toHaveTextContent("give or take");
  });

  it("says what the event costs, or that this isn't clear, only when nothing else was changed", () => {
    const unclear = { turns: { value: 0.4, margin: 0.66 }, turns_difference: "NotClear" } as const;
    show([PLAIN, WIPED], runComparison(unclear));
    expect(tile("What Wrath of God after turn 6 costs")).toHaveTextContent("No clear difference0.4 turns later, give or take 0.7");
    cleanup();

    // It costs nothing when the deck wins sooner with it.
    show([PLAIN, WIPED], runComparison({ turns: { value: -2, margin: 0.5 } }));
    expect(tile("Difference")).toHaveTextContent("2.0 turns sooner");
    cleanup();

    const changes: Partial<RunChange>[] = [
      { cards_in: ["Goblin Guide"] }, { cards_out: ["Shock"] }, { commanders: "Different" }, { opponents: "Different" },
      { events: "Other" }, { events: "Same" },
    ];
    for (const change of changes) {
      show([PLAIN, WIPED], runComparison({ change }));
      expect(tile("Difference")).toHaveTextContent("1.7 turns later");
      expect(screen.queryByText(/^What .* costs$/)).toBeNull();
      cleanup();
    }
  });

  it("shows the cards that were changed between the runs, and all of them on request", async () => {
    show([PLAIN, WIPED], runComparison({ change: { cards_in: ["Goblin Guide", "Mountain", "Mountain"], cards_out: ["Shock"] } }));
    const [, second] = within(screen.getByRole("list", { name: "The two runs" })).getAllByRole("listitem");
    expect(second).toHaveTextContent("In: Goblin Guide, 2 Mountain");
    expect(second).toHaveTextContent("Out: Shock");
    expect(within(second).queryByRole("button")).toBeNull();
    cleanup();

    const many = ["Abrade", "Brute", "Chieftain", "Demolish", "Embercleave", "Fling", "Goblin Guide"];
    show([PLAIN, WIPED], runComparison({ change: { cards_in: many, cards_out: ["Shock"] } }));
    const key = screen.getByRole("list", { name: "The two runs" });
    expect(key).toHaveTextContent("In: Abrade, Brute, Chieftain, Demolish and 3 more");
    await userEvent.click(within(key).getByRole("button", { name: "Show all changed cards" }));
    expect(key).toHaveTextContent("In: Abrade, Brute, Chieftain, Demolish, Embercleave, Fling, Goblin Guide");
  });

  // The commander is in the deck's cards: swapped with one of them, it is neither "In" nor "Out".
  it("says that the commander changed, also when the cards are the same", () => {
    show([PLAIN, WIPED], runComparison({ change: { commanders: "Different" } }));
    const [first, second] = within(screen.getByRole("list", { name: "The two runs" })).getAllByRole("listitem");
    expect(second).toHaveTextContent("The commander changed.");
    expect(second).not.toHaveTextContent(/In:|Out:/);
    expect(first).not.toHaveTextContent("The commander changed.");
    cleanup();

    show([PLAIN, WIPED], runComparison({ change: { cards_in: ["Goblin Guide"] } }));
    expect(screen.getByRole("list", { name: "The two runs" })).not.toHaveTextContent("The commander changed.");
  });

  it("names the last turn of the second run when it is another one", () => {
    show([PLAIN, runResults({ ...WIPED.header, turn_limit: 15 }, WIPED.summary)], COSTS);
    expect(tile("Won by turn 20")).toHaveTextContent("Wrath of God after turn 6: 95 of 100 by turn 15");
  });

  it("says that a difference may come from the program", () => {
    show([PLAIN, WIPED], COSTS);
    expect(screen.queryByText(/different versions of the program/)).toBeNull();
    cleanup();

    // Then it isn't put down to the event.
    show([PLAIN, runResults({ ...WIPED.header, build: "older" })], COSTS);
    expect(screen.getByText(/different versions of the program/)).toBeInTheDocument();
    expect(tile("Difference")).toHaveTextContent("1.7 turns later");
    expect(screen.queryByText(/^What .* costs$/)).toBeNull();
  });

  it("shows the details of the run that is chosen", async () => {
    show([PLAIN, WIPED], COSTS);
    expect(rowsOf(section("How it won"))).toHaveLength(5);

    await userEvent.click(screen.getByRole("radio", { name: "Wrath of God after turn 6" }));

    expect(rowsOf(section("How it won"))).toEqual(["Damage or life loss95", "No win by turn 202", "Killed by its own cards3"]);
  });

  it("offers no choice of details for one run", () => {
    show([PLAIN]);
    expect(screen.queryByRole("radiogroup", { name: "Details of" })).toBeNull();
  });
});

describe("RunResults — while a run goes on", () => {
  it("keeps what the player has opened and sorted", async () => {
    const going = (finished: number) =>
      runResults({ ...PLAIN.header, state: "Running", finished, counted: finished, games: 500 }, SUMMARY, runGames(finished));
    const update = show([going(200)]);
    await userEvent.click(screen.getByRole("button", { name: "Show all turns" }));
    await userEvent.click(within(section("All cards")).getByRole("button", { name: "Drawn" }));
    await userEvent.click(screen.getByRole("button", { name: "Show 50 more" }));

    act(() => update([going(230)]));

    expect(within(section("Lands and mana")).getByRole("table")).toBeInTheDocument();
    expect(within(section("All cards")).getByRole("columnheader", { name: "Drawn" })).toHaveAttribute("aria-sort", "descending");
    expect(within(section("Games")).getAllByRole("listitem")).toHaveLength(100);
  });
});

describe("RunResults — a run with a game plan", () => {
  const PLANNED = runResults(runHeader({ ...HUNDRED, id: "1-2", typical_win: 9, plan_rules: 4 }));
  const change = { events: "Same", plan: "Different" } as const;
  const faster = runComparison({ turns: { value: -1.27, margin: 0.41 }, change });

  it("says how many rules the bot followed", () => {
    show([PLANNED]);
    expect(screen.getByText("Game plan: 4 rules")).toBeInTheDocument();
    cleanup();

    show([PLAIN]);
    expect(screen.queryByText(/^Game plan/)).toBeNull();
  });

  it("says how many turns the plan brings, with the margin", () => {
    show([PLAIN, PLANNED], faster);

    const key = screen.getByRole("list", { name: "The two runs" });
    expect(rowsOf(key)).toEqual([expect.stringMatching(/^Without the game plan/), expect.stringMatching(/^With the game plan.*Game plan: 4 rules$/)]);
    expect(tile("What the game plan brings")).toHaveTextContent(
      "1.3 turns soonergive or take 0.4A game without a win counts as turn 21.",
    );
  });

  it("claims nothing that chance could have done", () => {
    show([PLAIN, PLANNED], runComparison({ turns: { value: -0.3, margin: 0.5 }, turns_difference: "NotClear", change }));

    expect(tile("What the game plan brings")).toHaveTextContent(
      "No clear difference0.3 turns sooner, give or take 0.5",
    );
  });

  it("doesn't say that a plan brings something when the deck wins later with it", () => {
    show([PLAIN, PLANNED], runComparison({ turns: { value: 1.27, margin: 0.41 }, change }));

    expect(tile("Difference")).toHaveTextContent("1.3 turns laterWith the game plan against Without the game plangive or take 0.4");
  });

  it("doesn't put down to the plan, or to an event, what may come from the other", () => {
    show([PLAIN, runResults({ ...PLANNED.header, events: [WIPE] })], runComparison({ change: { events: "Added", plan: "Different" } }));
    expect(tile("Difference")).toHaveTextContent("Wrath of God after turn 6, with the game plan against No events, without a game plan");
    cleanup();

    show([PLAIN, PLANNED], runComparison({ change: { ...change, cards_in: ["Goblin Guide"] } }));
    expect(tile("Difference")).toBeInTheDocument();
  });

  // A run from before there were plans has none either, and its bot played worse for other reasons, too.
  it("doesn't put down to the plan what may come from another version of the program", () => {
    show([runResults({ ...PLAIN.header, build: "older" }), PLANNED], faster);

    expect(screen.getByText(/different versions of the program/)).toBeInTheDocument();
    expect(tile("Difference")).toHaveTextContent("1.3 turns soonerWith the game plan against Without the game plangive or take 0.4");
    expect(screen.queryByText("What the game plan brings")).toBeNull();
  });

  it("says so when the plan was changed", () => {
    show([PLANNED, { ...PLANNED, header: { ...PLANNED.header, id: "1-3" } }], faster);

    expect(screen.getByText("The game plan changed.")).toBeInTheDocument();
    expect(tile("Difference")).toBeInTheDocument();
    cleanup();

    // That much the names say already.
    show([PLAIN, PLANNED], faster);
    expect(screen.queryByText("The game plan changed.")).toBeNull();
  });
});
