import type { NavigateFunction } from "react-router";

import { PASSIVE_DIFFICULTY } from "../constants/ai";
import { ACTIVE_DECK_KEY, isRandomDeckSelection, touchDeckPlayed } from "../constants/storage";
import { FORMAT_DEFAULTS } from "../stores/multiplayerStore";
import { launchAiGame } from "./aiGameLaunch";
import type { ParsedDeck } from "./deckParser";
import type { LaunchDeckSnapshot } from "./deckSubmission";
import { loadActiveGame, saveActiveGame, type AiSeatMeta } from "./gamePersistence";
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

// The game's record is cleared when the game ends, and its deck is needed after that, for a rematch.
let dealt: { gameId: string; deck: LaunchDeckSnapshot } | undefined;

/**
 * Remember the deck this solo game was dealt, here and in the game's record. The active deck cannot
 * stand in for it: a Random pick is drawn again at each start, and the player can make another deck
 * active before they continue this game.
 */
export function keepSoloDeck(gameId: string, deck: LaunchDeckSnapshot): void {
  dealt = { gameId, deck };
  const active = loadActiveGame();
  if (active?.id === gameId) saveActiveGame({ ...active, launchDeck: deck });
}

/** The deck this solo game was dealt, when it is known. */
export function soloDeckOf(gameId: string): LaunchDeckSnapshot | undefined {
  if (dealt?.gameId === gameId) return dealt.deck;
  const active = loadActiveGame();
  return active?.id === gameId ? active.launchDeck : undefined;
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
