import { useCallback, useEffect, useReducer, useRef, useState } from "react";

import {
  NoAnswerError,
  askBotLab,
  deleteRun,
  isGoing,
  isPlanLeftOut,
  isUnreadable,
  listRuns,
  startRun,
  stopRun,
  type BotLab,
  type ListedRun,
  type RunHeader,
  type RunSettings,
  type StartOutcome,
} from "../services/botRuns";

/** How often the program is asked while a run goes on, or while it has to come back. */
const ASK_EVERY_MS = 1000;

export type BotLabConnection =
  /** The program hasn't answered yet. */
  | "asking"
  | "open"
  /** It answers, but couldn't say which runs there are. */
  | "unreadable"
  /** Nobody is there: its window was closed. */
  | "closed"
  /** It takes the questions and doesn't answer them. */
  | "silent"
  /** The app is served by something else, which plays no games. */
  | "absent";

/** Whether the program has to come back before the page can show how things stand. */
export function isLost(connection: BotLabConnection): boolean {
  return connection === "closed" || connection === "silent";
}

interface BotRunsState {
  connection: BotLabConnection;
  lab: BotLab | null;
  /** Newest first. */
  runs: ListedRun[];
  /** The run that came to its end while the page was open. */
  ended: RunHeader | null;
}

type BotRunsEvent =
  | { type: "Answered"; lab: BotLab; runs: ListedRun[] }
  | { type: "Failed"; connection: Exclude<BotLabConnection, "asking" | "open"> }
  | { type: "RunChanged"; run: RunHeader }
  | { type: "RunDeleted"; id: string };

const NOTHING_KNOWN: BotRunsState = { connection: "asking", lab: null, runs: [], ended: null };

/** The run that goes on; the program plays one at a time. */
export function goingRun(runs: readonly ListedRun[]): RunHeader | undefined {
  return runs.find(isGoing);
}

function withRuns(state: BotRunsState, runs: ListedRun[]): BotRunsState {
  // The run that the page was following, or the one it has already seen end; a new run takes its place.
  const followed = goingRun(state.runs) ?? state.ended;
  const ended = goingRun(runs) ? undefined : runs.find((run) => run.id === followed?.id);
  return { ...state, runs, ended: ended && !isUnreadable(ended) ? ended : null };
}

function botRunsReducer(state: BotRunsState, event: BotRunsEvent): BotRunsState {
  switch (event.type) {
    case "Answered":
      return { ...withRuns(state, event.runs), connection: "open", lab: event.lab };
    case "Failed":
      return { ...state, connection: event.connection };
    case "RunChanged": {
      const { run } = event;
      const known = state.runs.some(({ id }) => id === run.id);
      return withRuns(state, known ? state.runs.map((other) => (other.id === run.id ? run : other)) : [run, ...state.runs]);
    }
    case "RunDeleted":
      return withRuns(state, state.runs.filter(({ id }) => id !== event.id));
  }
}

export interface BotRuns extends BotRunsState {
  start: (settings: RunSettings) => Promise<StartOutcome>;
  stop: (id: string) => Promise<void>;
  remove: (id: string) => Promise<void>;
  /** Asks how things stand, for a page that got no answer to a question of its own. */
  refresh: () => Promise<void>;
}

/**
 * The program that plays the bot games, and its runs, as they stand. It is asked when the page opens or is seen again,
 * and every second while a run starts or goes on, or the program doesn't answer.
 */
export function useBotRuns(): BotRuns {
  const [state, dispatch] = useReducer(botRunsReducer, NOTHING_KNOWN);
  // A newer build may answer after the window was closed, so it has to say again what it is.
  const lab = useRef<BotLab | null>(null);
  // An answer counts only if nothing was asked or changed since it was asked for.
  const latest = useRef(0);

  const lost = useCallback(({ kind }: NoAnswerError) => {
    lab.current = null;
    dispatch({ type: "Failed", connection: kind });
  }, []);

  const ask = useCallback(async () => {
    const asked = ++latest.current;
    const isLate = () => asked !== latest.current;
    try {
      const about = lab.current ?? (await askBotLab());
      const runs = about && (await listRuns());
      if (isLate()) return;
      lab.current = about;
      dispatch(about && runs ? { type: "Answered", lab: about, runs } : { type: "Failed", connection: "absent" });
    } catch (error) {
      if (isLate()) return;
      if (error instanceof NoAnswerError) lost(error);
      else dispatch({ type: "Failed", connection: "unreadable" });
    }
  }, [lost]);

  /** Has the program change something. It is the page's newest word on the runs, so older answers are dropped. */
  const change = useCallback(async <T,>(request: () => Promise<T>): Promise<T> => {
    try {
      return await request();
    } catch (error) {
      if (error instanceof NoAnswerError) lost(error);
      throw error;
    } finally {
      latest.current++;
    }
  }, [lost]);

  // The program answers a start only when it has read the cards. The run is in its list before that.
  const [starting, setStarting] = useState(false);
  const start = useCallback(async (settings: RunSettings) => {
    setStarting(true);
    try {
      const outcome = await change(() => startRun(settings));
      if (outcome.type === "Started") {
        dispatch({ type: "RunChanged", run: outcome.run });
        if (isPlanLeftOut(settings, outcome.run)) {
          // Another program than the page thought: an older one, started while the page was in sight.
          lab.current = null;
          void ask();
        }
      } else {
        // The refused run is gone from the list, and there may be one from elsewhere that this page doesn't know yet.
        void ask();
      }
      return outcome;
    } finally {
      setStarting(false);
    }
  }, [ask, change]);

  const stop = useCallback(async (id: string) => {
    const run = await change(() => stopRun(id));
    dispatch({ type: "RunChanged", run });
  }, [change]);

  const remove = useCallback(async (id: string) => {
    await change(() => deleteRun(id));
    dispatch({ type: "RunDeleted", id });
  }, [change]);

  useEffect(() => {
    const askWhenSeen = () => {
      if (document.visibilityState !== "visible") return;
      // While nobody looked, it may have been closed and a newer one started.
      lab.current = null;
      void ask();
    };
    askWhenSeen();
    document.addEventListener("visibilitychange", askWhenSeen);
    return () => document.removeEventListener("visibilitychange", askWhenSeen);
  }, [ask]);

  const waiting = starting || isLost(state.connection) || goingRun(state.runs) !== undefined;
  useEffect(() => {
    if (!waiting) return;
    let timer: ReturnType<typeof setTimeout>;
    let over = false;
    const askAgain = () => {
      timer = setTimeout(async () => {
        if (document.visibilityState === "visible") await ask();
        if (!over) askAgain();
      }, ASK_EVERY_MS);
    };
    askAgain();
    return () => {
      over = true;
      clearTimeout(timer);
    };
  }, [ask, waiting]);

  return { ...state, start, stop, remove, refresh: ask };
}
