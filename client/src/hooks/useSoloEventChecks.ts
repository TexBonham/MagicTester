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

/** The engine's check of each event's card, in the order of `events`. It is asked once about each name. */
export function useSoloEventChecks(events: readonly SoloEvent[]): SoloEventCheck[] {
  const [answers, setAnswers] = useState<ReadonlyMap<string, SoloEventCheck>>(new Map());
  const asked = useRef(new Set<string>());

  useEffect(() => {
    for (const { card } of events) {
      const name = card.trim();
      if (!name || asked.current.has(name)) continue;
      asked.current.add(name);
      void checkScheduledEventCard(name)
        .catch((): SoloEventCheck => "Failed")
        .then((answer) => setAnswers((known) => new Map(known).set(name, answer)));
    }
  }, [events]);

  return events.map(({ card }) => {
    const name = card.trim();
    return name ? answers.get(name) ?? "Checking" : "Empty";
  });
}
