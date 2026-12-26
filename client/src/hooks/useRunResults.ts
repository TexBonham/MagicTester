import { useEffect, useState } from "react";

import {
  NoAnswerError,
  compareRuns,
  isGoing,
  loadRun,
  type RunComparison,
  type RunResults,
} from "../services/botRuns";
import type { BotRuns } from "./useBotRuns";

/** How often the results of a run that goes on are read. They are a lot more than its progress. */
const READ_EVERY_MS = 3000;

export type OpenedResults =
  | { status: "reading" }
  /** One of the runs doesn't exist, or not any more. */
  | { status: "gone" }
  | { status: "failed" }
  | {
      status: "read";
      runs: RunResults[];
      /** Null for one run, and for two without a game in common. */
      comparison: RunComparison | null;
    };

async function readResults(ids: readonly string[]): Promise<OpenedResults> {
  const [runs, comparison] = await Promise.all([
    Promise.all(ids.map(loadRun)),
    ids.length === 2 ? compareRuns(ids[0], ids[1]) : null,
  ]);
  const found = runs.filter((run) => run !== null);
  return found.length < ids.length ? { status: "gone" } : { status: "read", runs: found, comparison };
}

/**
 * The results of one run or two: read when they are opened, every few seconds while one of them goes on, and once more
 * when it ends or the program is back. What was read stays until something newer is there.
 */
export function useRunResults(ids: readonly string[], { connection, runs, refresh }: BotRuns): OpenedResults {
  const opened = ids.join(" ");
  const [latest, setLatest] = useState<{ opened: string; results: OpenedResults } | null>(null);
  const answers = connection === "open" || connection === "unreadable";
  const going = runs.some((run) => isGoing(run) && ids.includes(run.id));

  useEffect(() => {
    if (!answers) return;
    let over = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const show = (results: OpenedResults) => {
      if (!over) setLatest({ opened, results });
    };
    let unanswered = false;
    const read = async () => {
      unanswered = false;
      try {
        show(await readResults(opened.split(" ")));
      } catch (error) {
        if (error instanceof NoAnswerError) {
          // If the program is gone, the page itself says so, and what was read stays.
          unanswered = true;
          void refresh();
        } else {
          show({ status: "failed" });
        }
      }
    };
    const keepReading = () => {
      if (over || !(going || unanswered)) return;
      timer = setTimeout(async () => {
        if (document.visibilityState === "visible") await read();
        keepReading();
      }, READ_EVERY_MS);
    };
    // The first time also while nobody looks: a run that is over isn't read again when the page is seen.
    void read().then(keepReading);
    return () => {
      over = true;
      clearTimeout(timer);
    };
  }, [answers, going, opened, refresh]);

  return latest?.opened === opened ? latest.results : { status: "reading" };
}
