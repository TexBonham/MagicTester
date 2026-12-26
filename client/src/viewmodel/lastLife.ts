import type { GameAction, ObjectAction } from "../adapter/types.ts";

/**
 * Whether the engine names `answer` among the answers to the standing question that the
 * player pays for with their last life (`derived.last_life_answers`, CR 704.5a).
 *
 * Compared by value: the engine publishes plain serialized actions, and an action offered
 * for an object carries the id of its offer beside them.
 */
export function takesTheLastLife(
  named: readonly GameAction[] | undefined,
  answer: ObjectAction,
): boolean {
  if (!named?.length) return false;
  const asked = wire(answer);
  return named.some((action) => wire(action) === asked);
}

function wire(action: GameAction): string {
  return JSON.stringify([action.type, "data" in action ? action.data : null]);
}
