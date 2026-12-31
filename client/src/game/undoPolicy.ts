import type { GameAction, GameEvent, GameState, ObjectId, PlayerActionKind } from "../adapter/types";
import { MAX_UNDO_HISTORY, PLAYER_ID, UNDOABLE_ACTIONS } from "../constants/game";

/** How many plays a solo practice game can take back. */
const SOLO_UNDO_HISTORY = 20;

/**
 * What even solo practice does not count as a play: conceding, sandbox edits, what the app reports by
 * its own clock, backing out of a play, and settings (the engine's `is_actor_scoped_preference`). The
 * app sends its settings again on every board an undo restores (`useGameplayPreferencesSync`), so a
 * step for one would bring the next undo back to the board it left.
 */
const NOT_A_PLAY: ReadonlySet<string> = new Set<GameAction["type"]>([
  "Concede",
  "Debug",
  "GrantDebugPermission",
  "RevokeDebugPermission",
  "SayPhrase",
  "CancelCast",
  "SetPhaseStops",
  "SetPriorityPassingMode",
  "UnAction",
  "CancelAutoPass",
  "SetPriorityYield",
  "SetMayTriggerAutoChoice",
  "SetReplacementAutoChoice",
  "SetTriggerOrderTemplate",
  "SetLoopRecordingKey",
  "ReorderHand",
]);

/** Library looks the engine reports as events. */
const LIBRARY_LOOKS: ReadonlySet<PlayerActionKind> = new Set<PlayerActionKind>(["SearchedLibrary", "Scry", "Surveil"]);

/**
 * Whether undo can take back an action of this type by the local player. `type` is an action's, or
 * the name of an engine-authored answer that carries no action ("PassTurnInteraction", "PromptInteraction").
 */
export function isUndoable(type: string, solo: boolean): boolean {
  return solo ? !NOT_A_PLAY.has(type) : UNDOABLE_ACTIONS.has(type);
}

/** How many plays undo keeps. */
export function undoLimit(solo: boolean): number {
  return solo ? SOLO_UNDO_HISTORY : MAX_UNDO_HISTORY;
}

function isVisible(board: GameState, id: ObjectId): boolean {
  return board.objects[id]?.display_visible_to_viewer ?? false;
}

/**
 * Whether the player saw cards of their library between two boards the engine showed them: `to`, the
 * one an undo restores, and `from`, the one it leaves. Either the library's size changed, or the
 * engine shows a card now that it hid then, wherever that card is: a draw, a scry that kept the card
 * on top, a new opening hand.
 */
export function sawHiddenCards(from: GameState, to: GameState): boolean {
  const { library } = to.players[PLAYER_ID];
  return from.players[PLAYER_ID].library.length !== library.length
    || library.some((id) => isVisible(from, id) && !isVisible(to, id));
}

/** Whether the event says the player backed out of casting a spell. */
export function isCancelledCast(event: GameEvent): boolean {
  return event.type === "SpellCastCancelled" && event.data.player_id === PLAYER_ID;
}

/**
 * Whether the event says the player looked through library cards. `sawHiddenCards` cannot tell once
 * the library is shuffled, because the engine then hides the cards again: a search that finds nothing.
 */
export function isLibraryLook(event: GameEvent): boolean {
  return event.type === "PlayerPerformedAction"
    && event.data.player_id === PLAYER_ID
    && LIBRARY_LOOKS.has(event.data.action);
}
