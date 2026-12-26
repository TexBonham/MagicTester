import { useCallback, useEffect, useReducer, useRef } from "react";

import {
  NoAnswerError,
  deleteRun,
  fetchBotLab,
  listRuns,
  startRun,
  stopRun,
  type BotLab,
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
  /** Nothing answers: its window was closed. */
  | "closed"
  /** The app is served by something else, which plays no games. */
  | "absent";

interface BotRunsState {
  connection: BotLabConnection;
  lab: BotLab | null;
  /** Newest first. */
  runs: RunHeader[];
  /** The run that came to its end while the page was open. */
  ended: RunHeader | null;
}

type BotRunsEvent =
  | { type: "Answered"; lab: BotLab; runs: RunHeader[] }
  | { type: "Failed"; connection: Exclude<BotLabConnection, "asking" | "open"> }
  | { type: "RunChanged"; run: RunHeader }
  | { type: "RunDeleted"; id: string };

const NOTHING_KNOWN: BotRunsState = { connection: "asking", lab: null, runs: [], ended: null };

/** The run that goes on; the program plays one at a time. */
export function goingRun(runs: readonly RunHeader[]): RunHeader | undefined {
  return runs.find((run) => run.state === "Running");
}

function withRuns(state: BotRunsState, runs: RunHeader[]): BotRunsState {
  // The run that the page was following, or the one it has already seen end; a new run takes its place.
  const followed = goingRun(state.runs) ?? state.ended;
  const ended = goingRun(runs) ? undefined : runs.find((run) => run.id === followed?.id);
  return { ...state, runs, ended: ended ?? null };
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
}

/**
 * The program that plays the bot games, and its runs, as they stand. It is asked when the page opens or is seen again,
 * and every second while a run goes on or the program doesn't answer.
 */
export function useBotRuns(): BotRuns {
  const [state, dispatch] = useReducer(botRunsReducer, NOTHING_KNOWN);
  // A newer build may answer after the window was closed, so it has to say again what it is.
  const lab = useRef<BotLab | null>(null);
  // An answer counts only if nothing was asked or changed since it was asked for.
  const latest = useRef(0);

  const lost = useCallback(() => {
    lab.current = null;
    dispatch({ type: "Failed", connection: "closed" });
  }, []);

  const ask = useCallback(async () => {
    const asked = ++latest.current;
    const about = lab.current ?? (await fetchBotLab());
    try {
      const runs = await listRuns();
      if (asked !== latest.current) return;
      lab.current = about;
      dispatch(about ? { type: "Answered", lab: about, runs } : { type: "Failed", connection: "absent" });
    } catch (error) {
      if (asked !== latest.current) return;
      if (error instanceof NoAnswerError) lost();
      else dispatch({ type: "Failed", connection: about ? "unreadable" : "absent" });
    }
  }, [lost]);

  /** Has the program change something. It is the page's newest word on the runs, so older answers are dropped. */
  const change = useCallback(async <T,>(request: () => Promise<T>): Promise<T> => {
    try {
      return await request();
    } catch (error) {
      if (error instanceof NoAnswerError) lost();
      throw error;
    } finally {
      latest.current++;
    }
  }, [lost]);

  const start = useCallback(async (settings: RunSettings) => {
    const outcome = await change(() => startRun(settings));
    if (outcome.type === "Started") {
      dispatch({ type: "RunChanged", run: outcome.run });
    } else if (outcome.reason.type === "AnotherRunIsGoingOn") {
      // It was started elsewhere, so this page doesn't know it yet.
      void ask();
    }
    return outcome;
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
      if (document.visibilityState === "visible") void ask();
    };
    askWhenSeen();
    document.addEventListener("visibilitychange", askWhenSeen);
    return () => document.removeEventListener("visibilitychange", askWhenSeen);
  }, [ask]);

  const waiting = state.connection === "closed" || goingRun(state.runs) !== undefined;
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

  return { ...state, start, stop, remove };
}
