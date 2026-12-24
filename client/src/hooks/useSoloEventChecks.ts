import { useEffect, useRef, useState } from "react";

import type { EventCardCheck } from "../adapter/types";
import { checkScheduledEventCard } from "../services/engineRuntime";
import type { SoloEvent } from "../services/soloEvents";

/** What is known, before a solo game, about the card of one event. */
export type SoloEventCheck =
  | EventCardCheck
  /** No card is named. */
  | "Empty"
  /** The engine has not answered yet. */
  | "Checking"
  /** No answer from the engine: the card may or may not work. */
  | "Failed";

/** How long the list has to stay as it is before the engine is asked: a name in the middle of being typed is no card. */
const SETTLED_MS = 300;

/**
 * The engine's check of each event's card, in the order of `events`. It is asked once about each name,
 * and again at the next change of the list if it gave no answer.
 */
export function useSoloEventChecks(events: readonly SoloEvent[]): SoloEventCheck[] {
  const [answers, setAnswers] = useState<ReadonlyMap<string, SoloEventCheck>>(new Map());
  const asked = useRef(new Set<string>());

  useEffect(() => {
    const settled = setTimeout(() => {
      for (const { card } of events) {
        const name = card.trim();
        if (!name || asked.current.has(name)) continue;
        asked.current.add(name);
        void checkScheduledEventCard(name)
          .catch((): SoloEventCheck => {
            asked.current.delete(name);
            return "Failed";
          })
          .then((answer) => setAnswers((known) => new Map(known).set(name, answer)));
      }
    }, SETTLED_MS);
    return () => clearTimeout(settled);
  }, [events]);

  return events.map(({ card }) => {
    const name = card.trim();
    return name ? answers.get(name) ?? "Checking" : "Empty";
  });
}
