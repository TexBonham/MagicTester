import { useEffect, useRef, useState } from "react";

import type { EventCardCheck } from "../adapter/types";
import { checkScheduledEventCard } from "../services/engineRuntime";
import { SOLO_EVENT_AIMS, SOLO_EVENT_TIMINGS, type SoloEvent } from "../services/soloEvents";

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

/** What the engine is asked about an event: its card, what that is aimed at and when it is cast. Null without a card. */
function questionOf({ kind, card }: SoloEvent) {
  const name = card.trim();
  const aim = SOLO_EVENT_AIMS[kind];
  const timing = SOLO_EVENT_TIMINGS[kind];
  return name ? { name, aim, timing, key: `${aim} ${timing} ${name}` } : null;
}

/**
 * The engine's check of each event's card, in the order of `events`. It is asked once about each such question,
 * and again at the next change of the list if it gave no answer.
 */
export function useSoloEventChecks(events: readonly SoloEvent[]): SoloEventCheck[] {
  const [answers, setAnswers] = useState<ReadonlyMap<string, SoloEventCheck>>(new Map());
  const asked = useRef(new Set<string>());

  useEffect(() => {
    const settled = setTimeout(() => {
      for (const event of events) {
        const question = questionOf(event);
        if (!question || asked.current.has(question.key)) continue;
        const { name, aim, timing, key } = question;
        asked.current.add(key);
        void checkScheduledEventCard(name, aim, timing)
          .catch((): SoloEventCheck => {
            asked.current.delete(key);
            return "Failed";
          })
          .then((answer) => setAnswers((known) => new Map(known).set(key, answer)));
      }
    }, SETTLED_MS);
    return () => clearTimeout(settled);
  }, [events]);

  return events.map((event) => {
    const question = questionOf(event);
    return question ? answers.get(question.key) ?? "Checking" : "Empty";
  });
}
