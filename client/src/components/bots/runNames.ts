import type { TFunction } from "i18next";

import type { ScheduledEventRequest } from "../../adapter/types";
import type { RunHeader } from "../../services/botRuns";

/** So many events are named; more are only counted. */
const NAMED_EVENTS = 2;

/** "Wrath of God after turn 6": an event as part of a name. `eventText` says the same as a line of its own. */
function eventName(t: TFunction<"game">, { after_turn: turn, card, aim, timing }: ScheduledEventRequest): string {
  if (timing !== "InResponse") return t("bots.names.event", { card, turn });
  if (aim === "Commander") {
    return turn === 0 ? t("bots.names.onCommander", { card }) : t("bots.names.onCommanderAfter", { card, turn });
  }
  return turn === 0 ? t("bots.names.onNextSpell", { card }) : t("bots.names.onNextSpellAfter", { card, turn });
}

function eventNames(t: TFunction<"game">, events: readonly ScheduledEventRequest[]): string {
  const names = events.slice(0, NAMED_EVENTS).map((event) => eventName(t, event)).join(", ");
  const more = events.length - NAMED_EVENTS;
  return more > 0 ? t("bots.names.andMore", { events: names, count: more }) : names;
}

const sameEvent = (one: ScheduledEventRequest, other: ScheduledEventRequest) =>
  one.after_turn === other.after_turn && one.card === other.card && one.aim === other.aim
  && (one.timing ?? "OwnTurn") === (other.timing ?? "OwnTurn");

/** The events of `run` that `other` doesn't have; an event that comes twice counts twice. */
function ownEvents(run: RunHeader, other: RunHeader): ScheduledEventRequest[] {
  const left = [...other.events];
  return run.events.filter((event) => {
    const shared = left.findIndex((candidate) => sameEvent(event, candidate));
    if (shared >= 0) left.splice(shared, 1);
    return shared < 0;
  });
}

/** The events that the second run has and the first one hasn't. */
export function addedEventNames(t: TFunction<"game">, first: RunHeader, second: RunHeader): string {
  return eventNames(t, ownEvents(second, first));
}

/** Whether the name that `run` has beside `other` tells all of its events, so that nobody has to list them again. */
export function namesItsEvents(run: RunHeader, other: RunHeader): boolean {
  const own = ownEvents(run, other).length;
  return own === run.events.length && own <= NAMED_EVENTS;
}

/** Whether both runs have a game plan, of different length: that alone names them when nothing else is different. */
function plansDifferInLength(first: RunHeader, second: RunHeader): boolean {
  return Boolean(first.plan_rules && second.plan_rules) && first.plan_rules !== second.plan_rules;
}

/** Names two runs by what differs between them, or by their dates when nothing else does. */
export function runNames(
  t: TFunction<"game">, dateOf: (run: RunHeader) => string, first: RunHeader, second: RunHeader,
): [string, string] {
  const decksDiffer = first.deck_name !== second.deck_name;
  const opponentsDiffer = first.opponents !== second.opponents;
  const eventsDiffer = ownEvents(first, second).length > 0 || ownEvents(second, first).length > 0;

  const nameOf = (run: RunHeader, other: RunHeader): string => {
    const parts: string[] = [];
    if (decksDiffer) parts.push(run.deck_name);
    if (opponentsDiffer) parts.push(t("bots.facts.opponents", { count: run.opponents }));
    if (eventsDiffer) {
      const inList = parts.length > 0;
      const own = ownEvents(run, other);
      if (own.length > 0) parts.push(eventNames(t, own));
      else if (run.events.length === 0) parts.push(t(inList ? "bots.names.noEventsInList" : "bots.names.noEvents"));
      else {
        const missing = eventNames(t, ownEvents(other, run));
        parts.push(t(inList ? "bots.names.withoutInList" : "bots.names.without", { events: missing }));
      }
    }
    if (Boolean(run.plan_rules) !== Boolean(other.plan_rules)) {
      const inList = parts.length > 0;
      if (run.plan_rules) parts.push(t(inList ? "bots.names.withPlanInList" : "bots.names.withPlan"));
      else parts.push(t(inList ? "bots.names.withoutPlanInList" : "bots.names.withoutPlan"));
    }
    if (parts.length > 0) return parts.join(", ");
    return plansDifferInLength(run, other) ? t("bots.facts.plan", { count: run.plan_rules }) : dateOf(run);
  };
  return [nameOf(first, second), nameOf(second, first)];
}
