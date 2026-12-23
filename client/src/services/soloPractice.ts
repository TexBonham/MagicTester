import type { NavigateFunction } from "react-router";

import { PASSIVE_DIFFICULTY } from "../constants/ai";
import { ACTIVE_DECK_KEY, isRandomDeckSelection, touchDeckPlayed } from "../constants/storage";
import { FORMAT_DEFAULTS } from "../stores/multiplayerStore";
import { launchAiGame } from "./aiGameLaunch";
import type { ParsedDeck } from "./deckParser";
import type { AiSeatMeta } from "./gamePersistence";
import { withSavedDeckLibraryOrSkip } from "./savedDeckTransaction";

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
export function soloOpponentSeats(opponents: number): AiSeatMeta[] {
  return Array.from({ length: opponents }, () => ({
    difficulty: PASSIVE_DIFFICULTY,
    deckId: SOLO_OPPONENT_DECK_ID,
  }));
}

/** Whether these AI seats, as launched or as planned, are those of a solo practice game. */
export function isSoloPractice(seats: readonly Pick<AiSeatMeta, "deckId">[]): boolean {
  return seats.length > 0 && seats.every((seat) => seat.deckId === SOLO_OPPONENT_DECK_ID);
}

/**
 * Start a solo practice game: the active deck against do-nothing opponents. The seats go only to
 * the new game (its router state and resume pointer), never to the `aiSeats` preferences.
 */
export function launchSoloPractice(navigate: NavigateFunction, opponents: SoloOpponentCount): void {
  const deckName = localStorage.getItem(ACTIVE_DECK_KEY);
  if (deckName && !isRandomDeckSelection(deckName)) {
    void withSavedDeckLibraryOrSkip((txn) => touchDeckPlayed(txn, deckName), "run-unguarded");
  }
  launchAiGame(navigate, {
    formatConfig: FORMAT_DEFAULTS.Commander,
    resume: { difficulty: PASSIVE_DIFFICULTY, aiSeats: soloOpponentSeats(opponents) },
    query: `difficulty=${PASSIVE_DIFFICULTY}&format=Commander&players=${opponents + 1}&match=bo1`,
  });
}
