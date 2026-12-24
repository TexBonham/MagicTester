import type { EventAim, ScheduledEventRequest } from "../adapter/types";
import { SOLO_EVENTS_KEY } from "../constants/storage";

/** What the player wants to happen: it sets the card an event starts with and what that card is aimed at. */
export type SoloEventKind = "boardWipe" | "removeCommander" | "destroyArtifactOrEnchantment" | "other";

/** One row of the solo setup page: an opponent casts `card` after the player's own turn `afterTurn`. */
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
  other: "",
};

const SOLO_EVENT_AIMS: Record<SoloEventKind, EventAim> = {
  boardWipe: "BestTarget",
  removeCommander: "Commander",
  destroyArtifactOrEnchantment: "BestTarget",
  other: "BestTarget",
};

/** The kinds in the order they are offered. */
export const SOLO_EVENT_KINDS = Object.keys(SOLO_EVENT_CARDS) as SoloEventKind[];

export const MAX_SOLO_EVENTS = 20;
export const FIRST_EVENT_TURN = 1;
export const LAST_EVENT_TURN = 99;

/** The events in the form the engine starts a game with. */
export function toScheduledEvents(events: readonly SoloEvent[]): ScheduledEventRequest[] {
  return events.map(({ kind, afterTurn, card }) => ({
    after_turn: afterTurn,
    card: card.trim(),
    aim: SOLO_EVENT_AIMS[kind],
  }));
}

function isSoloEvent(value: unknown): value is SoloEvent {
  if (typeof value !== "object" || value === null) return false;
  const { kind, afterTurn, card } = value as Record<keyof SoloEvent, unknown>;
  return (SOLO_EVENT_KINDS as unknown[]).includes(kind)
    && typeof afterTurn === "number"
    && Number.isInteger(afterTurn)
    && afterTurn >= FIRST_EVENT_TURN
    && afterTurn <= LAST_EVENT_TURN
    && typeof card === "string";
}

/** The rows as the player left them, for whichever deck; none when they cannot be read. */
export function loadSoloEvents(): SoloEvent[] {
  try {
    const saved: unknown = JSON.parse(localStorage.getItem(SOLO_EVENTS_KEY) ?? "[]");
    return Array.isArray(saved) && saved.length <= MAX_SOLO_EVENTS && saved.every(isSoloEvent) ? saved : [];
  } catch {
    return [];
  }
}

/** Best-effort: without room in the browser the rows still count for the next game. */
export function saveSoloEvents(events: readonly SoloEvent[]): void {
  try {
    localStorage.setItem(SOLO_EVENTS_KEY, JSON.stringify(events));
  } catch {
    // Only the next visit to the page misses them.
  }
}
