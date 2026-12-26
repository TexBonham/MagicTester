import type { EventAim, EventTiming, ScheduledEventRequest } from "../adapter/types";
import { SOLO_EVENTS_KEY, type BOT_EVENTS_KEY } from "../constants/storage";

/** What the player wants to happen: it sets the card an event starts with and what that card is aimed at. */
export type SoloEventKind =
  | "boardWipe"
  | "removeCommander"
  | "destroyArtifactOrEnchantment"
  | "counterCommander"
  | "counterNextSpell"
  | "other";

/**
 * One row of the solo setup page: an opponent casts `card` after the player's own turn `afterTurn`, or in answer to
 * the first spell from then on that the kind is about.
 */
export interface SoloEvent {
  kind: SoloEventKind;
  afterTurn: number;
  /** As the player typed it: the engine also knows cards by their alternate names. */
  card: string;
}

/** The card each kind starts with; the player can name another one. */
export const SOLO_EVENT_CARDS: Record<SoloEventKind, string> = {
  boardWipe: "Wrath of God",
  removeCommander: "Swords to Plowshares",
  destroyArtifactOrEnchantment: "Naturalize",
  counterCommander: "Counterspell",
  counterNextSpell: "Counterspell",
  other: "",
};

/** What the card of each kind is aimed at. */
export const SOLO_EVENT_AIMS: Record<SoloEventKind, EventAim> = {
  boardWipe: "BestTarget",
  removeCommander: "Commander",
  destroyArtifactOrEnchantment: "BestTarget",
  counterCommander: "Commander",
  counterNextSpell: "BestTarget",
  other: "BestTarget",
};

/** When the opponent casts the card of each kind. */
export const SOLO_EVENT_TIMINGS: Record<SoloEventKind, EventTiming> = {
  boardWipe: "OwnTurn",
  removeCommander: "OwnTurn",
  destroyArtifactOrEnchantment: "OwnTurn",
  counterCommander: "InResponse",
  counterNextSpell: "InResponse",
  other: "OwnTurn",
};

/** The kinds in the order they are offered. */
export const SOLO_EVENT_KINDS = Object.keys(SOLO_EVENT_CARDS) as SoloEventKind[];

export const MAX_SOLO_EVENTS = 20;
export const LAST_EVENT_TURN = 99;

/** An opponent's turn comes after a turn of the player's, but a spell can be answered from the start of the game. */
export function firstEventTurn(kind: SoloEventKind): number {
  return SOLO_EVENT_TIMINGS[kind] === "InResponse" ? 0 : 1;
}

/** The events in the form the engine starts a game with. */
export function toScheduledEvents(events: readonly SoloEvent[]): ScheduledEventRequest[] {
  return events.map(({ kind, afterTurn, card }) => {
    const timing = SOLO_EVENT_TIMINGS[kind];
    return {
      after_turn: afterTurn,
      card: card.trim(),
      aim: SOLO_EVENT_AIMS[kind],
      // The engine's default is left out.
      ...(timing !== "OwnTurn" && { timing }),
    };
  });
}

function isSoloEvent(value: unknown): value is SoloEvent {
  if (typeof value !== "object" || value === null) return false;
  const { kind, afterTurn, card } = value as Record<keyof SoloEvent, unknown>;
  return (SOLO_EVENT_KINDS as unknown[]).includes(kind)
    && typeof afterTurn === "number"
    && Number.isInteger(afterTurn)
    && afterTurn >= firstEventTurn(kind as SoloEventKind)
    && afterTurn <= LAST_EVENT_TURN
    && typeof card === "string";
}

/** Where a page keeps its rows: Solo Practice and Bot Testing each have their own. */
export type SoloEventsKey = typeof SOLO_EVENTS_KEY | typeof BOT_EVENTS_KEY;

/** The rows as the player left them, for whichever deck; none when they cannot be read. */
export function loadSoloEvents(key: SoloEventsKey = SOLO_EVENTS_KEY): SoloEvent[] {
  try {
    const saved: unknown = JSON.parse(localStorage.getItem(key) ?? "[]");
    return Array.isArray(saved) && saved.length <= MAX_SOLO_EVENTS && saved.every(isSoloEvent) ? saved : [];
  } catch {
    return [];
  }
}

/** Best-effort: without room in the browser the rows still count for the next game. */
export function saveSoloEvents(events: readonly SoloEvent[], key: SoloEventsKey = SOLO_EVENTS_KEY): void {
  try {
    localStorage.setItem(key, JSON.stringify(events));
  } catch {
    // Only the next visit to the page misses them.
  }
}
