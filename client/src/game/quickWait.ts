import type { GameAction } from "../adapter/types";
import type { PlayLimit } from "../animation/director";
import { hasSlowerPacing } from "../animation/types";
import { usePreferencesStore } from "../stores/preferencesStore";

/**
 * The quick pace of solo practice. A solo player plays against opponents who do nothing, so what they
 * watch is the result of their own actions, over and over. Unless they have made something slower,
 * everything that one action of theirs sets off, the triggers, passes and turns after it included, is
 * shown within one short wait: each presentation is quickened to its share of what is left of it.
 */

/** What the presentations after one action are quickened to last, altogether. */
const WAIT_MS = 400;
/** When they are ended although a slow page has not shown them all. */
const WAIT_END_MS = 500;
/** The least a presentation is given. With less than this left, the rest is shown as at Instant. */
const LEAST_MS = 50;

/** The time spent on presentations since the player's last action. Each action has a record of its own,
 *  so that a presentation it ended early is not counted against what it sets off. */
let wait = { spentMs: 0 };

/** Whether the game goes at the quick pace: solo practice, with no pacing slider slower than its default. */
export function isQuickPace(soloPractice: boolean): boolean {
  return soloPractice && !hasSlowerPacing(usePreferencesStore.getState());
}

/** The player has acted: what this sets off has a wait of its own. */
export function renewQuickWait(): void {
  wait = { spentMs: 0 };
}

let finishEarlier: () => Promise<void> | undefined = () => undefined;

/** Registered by the dispatch pipeline, which the game store cannot import. */
export function setEarlierFinisher(finisher: () => Promise<void> | undefined): void {
  finishEarlier = finisher;
}

/**
 * The player answers a dialog, and the answer goes to the engine past the dispatch queue. What still
 * plays of an earlier action ends here as it does for a queued click, and the promise, returned only
 * then, settles once the board of that action is shown.
 */
export function answerPastQueue(): Promise<void> | undefined {
  renewQuickWait();
  return finishEarlier();
}

type AnswerQueue = <T>(answer: GameAction, send: () => Promise<T>) => Promise<T | undefined>;
let queueAnswer: AnswerQueue = (_answer, send) => send();

/** Registered by the dispatch pipeline, which the game store cannot import. */
export function setAnswerQueue(queue: AnswerQueue): void {
  queueAnswer = queue;
}

/** As `answerPastQueue`, for solo practice: the answer takes its place among the player's clicks. Undefined when it was not sent. */
export function answerInClickOrder<T>(answer: GameAction, send: () => Promise<T>): Promise<T | undefined> {
  return queueAnswer(answer, send);
}

/**
 * Show one presentation at the quick pace. `stackLength` is the number of spells and abilities on the
 * stack after it: each of them still has something to show, so each gets the same share.
 */
export async function playWithinQuickWait(
  stackLength: number,
  play: (limit: PlayLimit) => Promise<void>,
): Promise<void> {
  const current = wait;
  const leftMs = WAIT_MS - current.spentMs;
  const fitMs = leftMs < LEAST_MS ? 0 : Math.max(LEAST_MS, leftMs / (stackLength + 1));
  const startedAt = performance.now();
  try {
    await play({ fitMs, endMs: WAIT_END_MS - current.spentMs });
  } finally {
    current.spentMs += performance.now() - startedAt;
  }
}
