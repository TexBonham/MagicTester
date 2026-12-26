import type { NavigateFunction } from "react-router";

import { PASSIVE_DIFFICULTY } from "../constants/ai";
import { ACTIVE_DECK_KEY, isRandomDeckSelection, touchDeckPlayed } from "../constants/storage";
import { FORMAT_DEFAULTS } from "../stores/multiplayerStore";
import { launchAiGame } from "./aiGameLaunch";
import type { ParsedDeck } from "./deckParser";
import type { LaunchDeckSnapshot } from "./deckSubmission";
import type { LocalAiSeatPlan } from "./localAiSeatPlan";
import { clearGame, loadActiveGame, saveActiveGame, type ActiveGameMeta, type AiSeatMeta } from "./gamePersistence";
import { withSavedDeckLibraryOrSkip } from "./savedDeckTransaction";
import type { SoloEvent } from "./soloEvents";

/** Marks an AI seat that plays `SOLO_OPPONENT_DECK` instead of a deck from the catalog. */
export const SOLO_OPPONENT_DECK_ID = "solo:do-nothing";

/** A legal Commander deck of basic lands. Kenrith's color identity is all five colors, so every basic fits. */
export const SOLO_OPPONENT_DECK: ParsedDeck = {
  main: [
    { name: "Plains", count: 20 },
    { name: "Island", count: 20 },
    { name: "Swamp", count: 20 },
    { name: "Mountain", count: 20 },
    { name: "Forest", count: 19 },
  ],
  sideboard: [],
  commander: ["Kenrith, the Returned King"],
};

export const SOLO_OPPONENT_COUNTS = [1, 2, 3] as const;
export type SoloOpponentCount = (typeof SOLO_OPPONENT_COUNTS)[number];

/** One do-nothing seat per opponent. */
export function soloOpponentSeats(opponents: number): LocalAiSeatPlan[] {
  return Array.from({ length: opponents }, () => ({
    difficulty: PASSIVE_DIFFICULTY,
    deckId: SOLO_OPPONENT_DECK_ID,
  }));
}

/** Whether these AI seats, as launched or as planned, are those of a solo practice game. */
export function isSoloPractice(seats: readonly Pick<AiSeatMeta, "deckId">[]): boolean {
  return seats.length > 0 && seats.every((seat) => seat.deckId === SOLO_OPPONENT_DECK_ID);
}

/** What a solo game was started with, as its record names it. */
type SoloStart = Pick<ActiveGameMeta, "launchDeck" | "soloEvents">;

// The game's record is cleared when the game ends, and its start is needed after that, for a rematch.
let started: SoloStart & { gameId: string } | undefined;

/** Remember a part of this solo game's start, here and in the game's record. */
function keepStart(gameId: string, start: SoloStart): void {
  started = { ...(started?.gameId === gameId && started), ...start, gameId };
  const active = loadActiveGame();
  if (active?.id === gameId) saveActiveGame({ ...active, ...start });
}

function startOf<Part extends keyof SoloStart>(gameId: string, part: Part): SoloStart[Part] {
  const kept = started?.gameId === gameId ? started[part] : undefined;
  if (kept) return kept;
  const active = loadActiveGame();
  return active?.id === gameId ? active[part] : undefined;
}

/**
 * Remember the deck this solo game was dealt. The active deck cannot stand in for it: a Random pick is
 * drawn again at each start, and the player can make another deck active before they continue this game.
 */
export function keepSoloDeck(gameId: string, deck: LaunchDeckSnapshot): void {
  keepStart(gameId, { launchDeck: deck });
}

/** The deck this solo game was dealt, when it is known. */
export function soloDeckOf(gameId: string): LaunchDeckSnapshot | undefined {
  return startOf(gameId, "launchDeck");
}

/**
 * Remember the events this solo game was started with, to start it again. The setup page's list cannot
 * stand in for them: the player can change it before they continue this game. Not for a game without events.
 */
export function keepSoloEvents(gameId: string, events: readonly SoloEvent[]): void {
  keepStart(gameId, { soloEvents: events });
}

/** The events this solo game was started with, if it has any. */
export function soloEventsOf(gameId: string): readonly SoloEvent[] | undefined {
  return startOf(gameId, "soloEvents");
}

/**
 * Start a solo practice game: the active deck against do-nothing opponents, who cast the cards of
 * `events`. The seats go only to the new game (its router state and resume pointer), never to the
 * `aiSeats` preferences.
 *
 * The new game takes the one resume record. A solo game that had it goes, with its turn checkpoints:
 * nothing could open it any more, and together they are some 20 MB of the browser's storage.
 */
export function launchSoloPractice(
  navigate: NavigateFunction,
  opponents: SoloOpponentCount,
  events: readonly SoloEvent[],
): void {
  const deckName = localStorage.getItem(ACTIVE_DECK_KEY);
  if (deckName && !isRandomDeckSelection(deckName)) {
    void withSavedDeckLibraryOrSkip((txn) => touchDeckPlayed(txn, deckName), "run-unguarded");
  }
  const previous = loadActiveGame();
  launchAiGame(navigate, {
    formatConfig: FORMAT_DEFAULTS.Commander,
    resume: { difficulty: PASSIVE_DIFFICULTY, aiSeats: soloOpponentSeats(opponents) },
    query: `difficulty=${PASSIVE_DIFFICULTY}&format=Commander&players=${opponents + 1}&match=bo1`,
    soloEvents: events,
  });
  if (previous && isSoloPractice(previous.aiSeats ?? [])) void clearGame(previous.id);
}
