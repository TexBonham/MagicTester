import { useCallback, useEffect, useState } from "react";

import { NoAnswerError, loadReplay } from "../services/botRuns";
import { useReplayStore } from "../stores/replayStore";

/** A game of a run of bot games. */
export interface WatchedGame {
  run: string;
  number: number;
}

/** Why there is nothing to watch. */
export type WatchFailure = NoAnswerError["kind"] | "otherBuild" | "failed";

/**
 * Has the program play a game again and puts the recording into the replay viewer; does nothing without a game. The
 * viewer's own store says when it is there.
 */
export function useRunReplay(game: WatchedGame | null): { failure: WatchFailure | null; tryAgain: () => void } {
  const [failure, setFailure] = useState<WatchFailure | null>(null);
  const [attempt, setAttempt] = useState(0);
  const run = game?.run ?? null;
  const number = game?.number ?? null;

  useEffect(() => {
    if (run === null || number === null) return;
    let left = false;
    void (async () => {
      try {
        const answer = await loadReplay(run, number);
        if (left) return;
        if (answer.type === "OtherBuild") setFailure("otherBuild");
        else await useReplayStore.getState().loadReplay(answer.replay, answer.log);
      } catch (error) {
        if (!left) setFailure(error instanceof NoAnswerError ? error.kind : "failed");
      }
    })();
    return () => {
      left = true;
    };
  }, [attempt, number, run]);

  const tryAgain = useCallback(() => {
    setFailure(null);
    setAttempt((before) => before + 1);
  }, []);
  return { failure, tryAgain };
}
