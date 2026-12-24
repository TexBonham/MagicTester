import { PASSIVE_DIFFICULTY } from "../constants/ai";
import { getLocalGameBinding, useGameStore } from "../stores/gameStore";
import { debugLog } from "./debugLog";
import { dispatchPassiveSeats } from "./dispatch";

/**
 * Solo practice plays its do-nothing opponents, and the player's automatic passes, by one engine call
 * at a time instead of one step at a time. Both controllers use it, and both keep their single steps:
 * for every other game, for a position where the call has played nothing, and after a crash in one.
 */

/** The engine position at which the last call played nothing. */
let declinedAt: string | null = null;
/** The game that engine recovery put back after a call: another call could crash the same way. */
let restoredInstallation: string | null = null;

/** The opponents one call can play for, or null unless each of them does nothing. */
export function passiveSeatsOf(seats: readonly { playerId: number; difficulty: string }[]): number[] | null {
  return seats.length > 0 && seats.every(({ difficulty }) => difficulty === PASSIVE_DIFFICULTY)
    ? seats.map(({ playerId }) => playerId)
    : null;
}

/** Whether the next automatic step can be such a call. */
export function canPlayPassiveSeats(): boolean {
  const { soloPractice, localPosition } = useGameStore.getState();
  return soloPractice && localPosition !== undefined
    && localPosition.position !== declinedAt && localPosition.installation !== restoredInstallation
    && getLocalGameBinding() !== undefined;
}

/** Make the call. It never rejects: where it plays nothing, the single step that follows says what is wrong. */
export async function playPassiveSeats(seats: number[]): Promise<void> {
  // The board may have changed since the caller planned this.
  if (!canPlayPassiveSeats()) return;
  const { gameId, localPosition: before } = useGameStore.getState();
  try {
    if ((await dispatchPassiveSeats(seats)).status === "applied") return;
  } catch (error) {
    debugLog(`the call for the do-nothing seats was refused: ${error instanceof Error ? error.message : String(error)}`, "warn");
  }
  declinedAt = before?.position ?? null;
  const { gameId: currentGameId, localPosition: after } = useGameStore.getState();
  if (currentGameId === gameId && after && after.installation !== before?.installation) {
    restoredInstallation = after.installation;
  }
}
