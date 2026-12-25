import type { GameAction, GameState } from "../adapter/types.ts";
import { getPlayerId } from "../hooks/usePlayerId.ts";
import { effectivePriorityPassingMode } from "../stores/effectivePriorityPassingMode.ts";
import { useGameStore, type GameStore } from "../stores/gameStore.ts";
import { holdsFullControl } from "../stores/preferencesStore.ts";
import { dispatchActionWithOutcome, dispatchFollowingPass, reportActionError } from "./dispatch.ts";

const PASS: GameAction = { type: "PassPriority" };

/**
 * "Attack", pressed in the main phase: one press leads to the choice of attackers. The game first comes to the beginning
 * of combat, and stops there whenever the player could do something; where nothing else holds it, the press passes that
 * window too. Undo then goes back to the main phase in one step.
 *
 * It goes on only from the board that this press has brought, never from one that an undo, a reload or another pass
 * leads to. Where the game stays at the beginning of combat, the player's next pass leads to the attack.
 */
export async function goToAttack(): Promise<void> {
  if (!(await passed(dispatchActionWithOutcome(PASS)))) return;
  const board = await afterTheOpponents();
  if (board && leadsOnlyToAttackers(board)) await passed(dispatchFollowingPass());
}

/**
 * The board after the player's pass, once the opponents have passed as well and somebody has to decide something. Null
 * when the pass is taken back, or its game is left, before that.
 */
function afterTheOpponents(): Promise<GameState | null> {
  const { gameSessionGeneration, rewindCount } = useGameStore.getState();
  const me = getPlayerId();
  return new Promise((resolve) => {
    const look = (now: GameStore) => {
      const gone = now.gameSessionGeneration !== gameSessionGeneration || now.rewindCount !== rewindCount;
      if (!gone && now.waitingFor?.type === "Priority" && now.waitingFor.data.player !== me) return;
      stop();
      resolve(gone ? null : now.gameState);
    };
    const stop = useGameStore.subscribe(look);
    look(useGameStore.getState());
  });
}

/** Whether the pass is on the board. One that the engine refuses is said, as after any other click. */
async function passed(pass: ReturnType<typeof dispatchActionWithOutcome>): Promise<boolean> {
  const outcome = await pass;
  if (outcome.status === "refused") reportActionError(outcome.error, PASS);
  return outcome.status === "applied";
}

/** Whether the player is at the beginning of their own combat with nothing there but the way to the attack: no stack, no
 *  stop of theirs. Everything is read from the engine's board. */
function leadsOnlyToAttackers({ active_player, phase, stack, waiting_for, phase_stops, derived }: GameState): boolean {
  const me = getPlayerId();
  const next = derived?.pass_destination;
  return active_player === me && phase === "BeginCombat" && stack.length === 0
    && waiting_for.type === "Priority" && waiting_for.data.player === me
    && next?.type === "Step" && next.data === "DeclareAttackers"
    && !holdsFullControl(effectivePriorityPassingMode())
    && !phase_stops?.[me]?.some((stop) => stop.phase === "BeginCombat" && stop.scope !== "OpponentsTurns");
}
