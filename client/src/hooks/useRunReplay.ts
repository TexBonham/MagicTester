import { useCallback, useEffect, useState } from "react";

import { NoAnswerError, RunRefusedError, loadReplay, type RecordedGame, type ReplayAnswer } from "../services/botRuns";
import { useReplayStore } from "../stores/replayStore";

/** A game of a run of bot games. */
export interface WatchedGame {
  run: string;
  number: number;
}

/** Why there is nothing to watch. */
export type WatchFailure = "closed" | "tooLong" | "otherBuild" | "noSuchGame" | "unreadable" | "failed";

const REASONS = {
  NoSuchGame: "noSuchGame",
  OtherBuild: "otherBuild",
  TooLong: "tooLong",
} as const satisfies Record<Exclude<ReplayAnswer["type"], "Replay">, WatchFailure>;

/** Most games are played again in a few seconds. */
const USUAL_MS = 60_000;

function reasonOf(error: unknown): WatchFailure {
  if (error instanceof NoAnswerError) return "closed";
  return error instanceof RunRefusedError && error.reason === "Unreadable" ? "unreadable" : "failed";
}

type Outcome =
  | { type: "Failed"; reason: WatchFailure }
  /** The recording is in the viewer, or on its way there. */
  | { type: "Played"; matches: RecordedGame["matches"] };

interface RunReplay {
  failure: WatchFailure | null;
  /** The program has been playing the game for longer than usual. */
  takesLong: boolean;
  /** Whether the game ended as in the run, once it has been played again. */
  matches: RecordedGame["matches"] | null;
  tryAgain: () => void;
}

/**
 * Has the program play a game again and puts the recording into the replay viewer; does nothing without a game. The
 * viewer's own store says when it is there.
 */
export function useRunReplay(game: WatchedGame | null): RunReplay {
  const [last, setLast] = useState<{ of: string; outcome: Outcome } | null>(null);
  const [attempt, setAttempt] = useState(0);
  const [slow, setSlow] = useState<string | null>(null);
  const run = game?.run ?? null;
  const number = game?.number ?? null;
  // What is known of another game, or from the attempt before, says nothing about this one.
  const asked = `${run} ${number} ${attempt}`;

  useEffect(() => {
    if (run === null || number === null) return;
    let left = false;
    const timer = setTimeout(() => setSlow(asked), USUAL_MS);
    const end = (outcome: Outcome) => {
      if (!left) setLast({ of: asked, outcome });
    };
    void (async () => {
      try {
        const answer = await loadReplay(run, number);
        if (left) return;
        if (answer.type !== "Replay") {
          end({ type: "Failed", reason: REASONS[answer.type] });
          return;
        }
        end({ type: "Played", matches: answer.matches });
        await useReplayStore.getState().loadReplay(answer.replay, answer);
      } catch (error) {
        end({ type: "Failed", reason: reasonOf(error) });
      } finally {
        clearTimeout(timer);
      }
    })();
    return () => {
      left = true;
      clearTimeout(timer);
    };
  }, [asked, number, run]);

  const tryAgain = useCallback(() => setAttempt((before) => before + 1), []);
  const outcome = last?.of === asked ? last.outcome : null;
  return {
    failure: outcome?.type === "Failed" ? outcome.reason : null,
    takesLong: slow === asked,
    matches: outcome?.type === "Played" ? outcome.matches : null,
    tryAgain,
  };
}
