import type { PlayLimit } from "../animation/director";
import { hasDefaultPacing } from "../animation/types";
import { usePreferencesStore } from "../stores/preferencesStore";

/**
 * The quick pace of solo practice. A solo player plays against opponents who do nothing, so what they
 * watch is the result of their own actions, over and over. Unless they have set a pace of their own,
 * everything that one action of theirs sets off, the triggers, passes and turns after it included, is
 * shown within one short wait: each presentation is quickened to its share of what is left of it.
 */

/** What the presentations after one action are quickened to last, altogether. */
const WAIT_MS = 400;
/** When they are ended although a slow page has not shown them all. */
const WAIT_END_MS = 500;
/** The least a presentation is given. With less than this left, the rest is shown as at Instant. */
const LEAST_MS = 50;

/** How long the player has waited for presentations since their last action. */
let waitedMs = 0;

/** Whether the game goes at the quick pace: solo practice, with the pacing sliders where they were. */
export function isQuickPace(soloPractice: boolean): boolean {
  return soloPractice && hasDefaultPacing(usePreferencesStore.getState());
}

/** The player has acted: what this sets off has a wait of its own. */
export function renewQuickWait(): void {
  waitedMs = 0;
}

/**
 * Show one presentation at the quick pace. `stackLength` is the number of spells and abilities on the
 * stack after it: each of them still has something to show, so each gets the same share.
 */
export async function playWithinQuickWait(
  stackLength: number,
  play: (limit: PlayLimit) => Promise<void>,
): Promise<void> {
  const leftMs = WAIT_MS - waitedMs;
  const fitMs = leftMs < LEAST_MS ? 0 : Math.max(LEAST_MS, leftMs / (stackLength + 1));
  const startedAt = performance.now();
  try {
    await play({ fitMs, endMs: WAIT_END_MS - waitedMs });
  } finally {
    waitedMs += performance.now() - startedAt;
  }
}
