import { REPLAY_GAME_ID } from "../constants/game";
import { useGameStore } from "../stores/gameStore";

/**
 * Whether the board shows a recorded game. Its controls that would change a setting for the player's own games, such
 * as how the hand is sorted, are left out there.
 */
export function useIsReplay(): boolean {
  return useGameStore((s) => s.gameId === REPLAY_GAME_ID);
}
