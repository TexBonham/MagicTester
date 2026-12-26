import { useCallback, useEffect, useState } from "react";

import { NoAnswerError, RunRefusedError, loadReplay, type RecordedGame } from "../services/botRuns";
import { useReplayStore } from "../stores/replayStore";

/** A game of a run of bot games. */
export interface WatchedGame {
  run: string;
  number: number;
}

/** Why there is nothing to watch. */
export type WatchFailure = NoAnswerError["kind"] | "otherBuild" | "noSuchGame" | "unreadable" | "failed";

function reasonOf(error: unknown): WatchFailure {
  if (error instanceof NoAnswerError) return error.kind;
  return error instanceof RunRefusedError && error.reason === "Unreadable" ? "unreadable" : "failed";
}

type Outcome =
  | { type: "Failed"; reason: WatchFailure }
  /** The recording is in the viewer, or on its way there. */
  | { type: "Played"; matches: RecordedGame["matches"] };

interface RunReplay {
  failure: WatchFailure | null;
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
  const run = game?.run ?? null;
  const number = game?.number ?? null;
  // What is known of another game, or from the attempt before, says nothing about this one.
  const asked = `${run} ${number} ${attempt}`;

  useEffect(() => {
    if (run === null || number === null) return;
    let left = false;
    const end = (outcome: Outcome) => {
      if (!left) setLast({ of: asked, outcome });
    };
    void (async () => {
      try {
        const answer = await loadReplay(run, number);
        if (left) return;
        if (answer.type !== "Replay") {
          end({ type: "Failed", reason: answer.type === "OtherBuild" ? "otherBuild" : "noSuchGame" });
          return;
        }
        end({ type: "Played", matches: answer.matches });
        await useReplayStore.getState().loadReplay(answer.replay, answer);
      } catch (error) {
        end({ type: "Failed", reason: reasonOf(error) });
      }
    })();
    return () => {
      left = true;
    };
  }, [asked, number, run]);

  const tryAgain = useCallback(() => setAttempt((before) => before + 1), []);
  const outcome = last?.of === asked ? last.outcome : null;
  return {
    failure: outcome?.type === "Failed" ? outcome.reason : null,
    matches: outcome?.type === "Played" ? outcome.matches : null,
    tryAgain,
  };
}
