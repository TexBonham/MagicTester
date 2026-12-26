import type { TFunction } from "i18next";
import i18n from "i18next";
import { describe, expect, it } from "vitest";

import type { ScheduledEventRequest } from "../../../adapter/types";
import type { RunHeader } from "../../../services/botRuns";
import { runHeader } from "../../../test/helpers/fakeBotLab";
import { runNames } from "../runNames";

const t = i18n.getFixedT("en", "game") as TFunction<"game">;
const dateOf = (run: RunHeader) => `on ${run.started.slice(0, 10)}`;
const names = (first: Partial<RunHeader>, second: Partial<RunHeader>) =>
  runNames(t, dateOf, runHeader(first), runHeader(second));

const wipe: ScheduledEventRequest = { after_turn: 6, card: "Wrath of God", aim: "BestTarget" };
const counter: ScheduledEventRequest = { after_turn: 0, card: "Counterspell", aim: "Commander", timing: "InResponse" };
const late: ScheduledEventRequest = { after_turn: 3, card: "Negate", aim: "BestTarget", timing: "InResponse" };

describe("runNames", () => {
  it.each([
    ["the events", { events: [] }, { events: [wipe] }, ["No events", "Wrath of God after turn 6"]],
    ["when an event comes", { events: [wipe] }, { events: [{ ...wipe, after_turn: 9 }] }, ["Wrath of God after turn 6", "Wrath of God after turn 9"]],
    ["one event more", { events: [counter] }, { events: [counter, wipe] }, ["Without Wrath of God after turn 6", "Wrath of God after turn 6"]],
    ["the same event twice", { events: [wipe] }, { events: [wipe, wipe] }, ["Without Wrath of God after turn 6", "Wrath of God after turn 6"]],
    ["counterspells", { events: [counter] }, { events: [late] }, ["Counterspell on your commander", "Negate on your next spell after turn 3"]],
    ["many events", { events: [] }, { events: [wipe, counter, late, late] },
      ["No events", "Wrath of God after turn 6, Counterspell on your commander and 2 more"]],
    ["the deck", { deck_name: "Goblins" }, { deck_name: "Elves" }, ["Goblins", "Elves"]],
    ["the deck and the events", { deck_name: "Goblins" }, { deck_name: "Elves", events: [wipe] }, ["Goblins, no events", "Elves, Wrath of God after turn 6"]],
    ["the opponents", { opponents: 1 }, { opponents: 3 }, ["1 opponent", "3 opponents"]],
    ["nothing but the date", { started: "2026-12-24T09:00:00Z" }, { started: "2026-12-25T09:00:00Z" }, ["on 2026-12-24", "on 2026-12-25"]],
  ] as [string, Partial<RunHeader>, Partial<RunHeader>, string[]][])("names %s", (_, first, second, expected) => {
    expect(names(first, second)).toEqual(expected);
  });
});
