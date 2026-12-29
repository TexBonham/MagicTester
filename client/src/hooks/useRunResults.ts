import { useCallback, useEffect, useState } from "react";

import {
  NoAnswerError,
  RunRefusedError,
  compareRuns,
  isGoing,
  onlyEventsChanged,
  onlyPlanAdded,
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
  /** One of the runs is of a kind that this version can't read. */
  | { status: "unreadable" }
  | { status: "failed" }
  | {
      status: "read";
      /** Two in the order in which they are compared. */
      runs: RunResults[];
      /** Null for one run, and for two without a game in common. */
      comparison: RunComparison | null;
    };

/**
 * One run or two. When the first of two has the events of the second and more, or a game plan that the second hasn't,
 * and nothing else is different, not even the program, they change places: only so the difference is what these events
 * cost, or what the plan brings.
 */
async function readResults(ids: readonly string[]): Promise<OpenedResults> {
  const [runs, comparison] = await Promise.all([
    Promise.all(ids.map(loadRun)),
    ids.length === 2 ? compareRuns(ids[0], ids[1]) : null,
  ]);
  const found = runs.filter((run) => run !== null);
  if (found.length < ids.length) return { status: "gone" };
  if (comparison) {
    const [first, second] = found.map(({ header }) => header);
    if (onlyEventsChanged(comparison, "Removed", first, second) || onlyPlanAdded(comparison, second, first)) {
      return { status: "read", runs: found.reverse(), comparison: await compareRuns(ids[1], ids[0]) };
    }
  }
  return { status: "read", runs: found, comparison };
}

interface RunResultsRead {
  results: OpenedResults;
  /** The results are not the last ones, which couldn't be read. */
  outdated: boolean;
  tryAgain: () => void;
}

/**
 * The results of one run or two: read when they are opened, every few seconds while one of them goes on, and once more
 * when it ends or the program is back. What was read stays until something newer is there.
 */
export function useRunResults(
  ids: readonly string[], { connection, runs, refresh }: BotRuns,
): RunResultsRead {
  const opened = ids.join(" ");
  const [latest, setLatest] = useState<{ opened: string; results: OpenedResults; outdated: boolean } | null>(null);
  const [attempt, setAttempt] = useState(0);
  const answers = connection === "open" || connection === "unreadable";
  const going = runs.some((run) => isGoing(run) && ids.includes(run.id));

  useEffect(() => {
    if (!answers) return;
    let over = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const show = (results: OpenedResults) => {
      if (over) return;
      // One bad answer doesn't take away what is there.
      setLatest((before) =>
        results.status === "failed" && before?.opened === opened && before.results.status === "read"
          ? { ...before, outdated: true }
          : { opened, results, outdated: false });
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
        } else if (error instanceof RunRefusedError && error.reason === "Unreadable") {
          show({ status: "unreadable" });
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
  }, [answers, attempt, going, opened, refresh]);

  const tryAgain = useCallback(() => setAttempt((before) => before + 1), []);
  const current = latest?.opened === opened ? latest : null;
  return {
    results: current?.results ?? { status: "reading" },
    // While a run goes on, the next reading comes by itself.
    outdated: !going && (current?.outdated ?? false),
    tryAgain,
  };
}
