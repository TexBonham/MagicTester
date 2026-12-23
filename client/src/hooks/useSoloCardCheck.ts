import { useEffect, useState } from "react";

import { isRandomDeckSelection, loadSavedDeck } from "../constants/storage";
import { evaluateDeckCompatibility, type UnsupportedCard } from "../services/deckCompatibility";
import { commanderNames } from "../services/deckParser";

/** What is known, before a solo game, about whether the chosen deck's cards work. */
export type SoloCardCheckState =
  | { status: "checking" }
  /** The deck is drawn when the game starts, so there is nothing to check yet. */
  | { status: "random" }
  /** The saved deck is gone or damaged, so no game can start with it. */
  | { status: "unreadable" }
  /** No answer from the engine: the cards may or may not work. */
  | { status: "failed" }
  | {
      status: "checked";
      /** Names the engine has no card for. It refuses to start a game with any of them. */
      unknownCards: string[];
      /** Cards that may play wrongly: the commanders first, then in the engine's order. */
      unsupportedCards: UnsupportedCard[];
    };

const CHECKING: SoloCardCheckState = { status: "checking" };
const RANDOM: SoloCardCheckState = { status: "random" };
const UNREADABLE: SoloCardCheckState = { status: "unreadable" };
const FAILED: SoloCardCheckState = { status: "failed" };

async function checkSavedDeck(deckName: string): Promise<SoloCardCheckState> {
  const deck = loadSavedDeck(deckName);
  if (!deck) return UNREADABLE;
  try {
    const { unknown_cards, coverage } = await evaluateDeckCompatibility(deck, {
      selectedFormat: "Commander",
      selectedMatchType: "Bo1",
    });
    if (!coverage) return FAILED;
    const commanders = new Set(commanderNames(deck.commander));
    const isCommander = ({ name, entry_names = [] }: UnsupportedCard) =>
      [name, ...entry_names].some((spelling) => commanders.has(spelling));
    return {
      status: "checked",
      unknownCards: unknown_cards,
      unsupportedCards: [
        ...coverage.unsupported_cards.filter(isCommander),
        ...coverage.unsupported_cards.filter((card) => !isCommander(card)),
      ],
    };
  } catch {
    return FAILED;
  }
}

/**
 * Check the chosen deck's cards for solo practice; `null` while no deck is chosen.
 *
 * The setup page's deck list evaluates the same deck, but the result it hands the page cannot
 * answer this: it carries no coverage for a deck the list filters out (one with an unknown card,
 * say), an empty card list for a precon that is not saved yet, and nothing at all when the
 * evaluation fails. This asks `evaluateDeckCompatibility` the same question as the list's own
 * scans, so the two share one evaluation of the deck.
 */
export function useSoloCardCheck(deckName: string | null): SoloCardCheckState | null {
  const [answer, setAnswer] = useState<{ deckName: string; check: SoloCardCheckState } | null>(null);
  const savedDeckName = isRandomDeckSelection(deckName) ? null : deckName;

  useEffect(() => {
    if (savedDeckName === null) return;
    let cancelled = false;
    void checkSavedDeck(savedDeckName).then((check) => {
      if (!cancelled) setAnswer({ deckName: savedDeckName, check });
    });
    return () => {
      cancelled = true;
    };
  }, [savedDeckName]);

  if (deckName === null) return null;
  if (savedDeckName === null) return RANDOM;
  return answer?.deckName === savedDeckName ? answer.check : CHECKING;
}
