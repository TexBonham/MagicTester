import type { GameState, ObjectId, PlayerId, WaitingFor } from "../../adapter/types.ts";
import { resolveDeclareAttackersOwner } from "../../hooks/usePlayerId.ts";

const NOBODY: readonly ObjectId[] = [];

/**
 * The creatures that this viewer may declare as attackers, as the engine lists them; none outside such a prompt.
 * The engine publishes one list per living team member (CR 805.10b), and the viewer declares for the decision owner that
 * they answer for: their own seat, or the seat they control on a controlled turn. The lookup is keyed by the authenticated
 * local seat, not by the seat in view, because Mindslaver switches the view to the controlled seat while the engine's
 * bindings name the actor. Without a list for that owner the declarer's own counts, then the whole team's.
 */
export function offeredAttackers(
  gameState: GameState | null, waitingFor: WaitingFor | null | undefined, localPlayer: PlayerId,
): readonly ObjectId[] {
  if (waitingFor?.type !== "DeclareAttackers") return NOBODY;
  const { valid_attacker_ids_by_owner: byOwner, declarer_valid_attacker_ids, valid_attacker_ids } = waitingFor.data;
  const owner = resolveDeclareAttackersOwner(gameState, localPlayer);
  return (owner != null ? byOwner?.[String(owner)] : undefined) ?? declarer_valid_attacker_ids ?? valid_attacker_ids ?? NOBODY;
}
