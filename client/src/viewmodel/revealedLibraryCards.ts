import type { GameObject, GameState, PlayerId } from "../adapter/types.ts";
import { getPlayerZoneIds, isLibraryCardRevealedToViewer } from "./gameStateView.ts";

/**
 * The cards of any library that everybody sees, in the engine's order. `revealed_cards`
 * is the public set, so the engine un-redacts these for every viewer; guard against a redacted name
 * defensively only.
 */
export function revealedLibraryCards(gameState: GameState | null): GameObject[] {
  const ids = gameState?.revealed_cards;
  if (!gameState || !ids || ids.length === 0) return [];

  const libraryIds = new Set(gameState.players.flatMap((player) => player.library ?? []));
  return ids.flatMap((id) => {
    const obj = libraryIds.has(id) ? gameState.objects[id] : undefined;
    return obj?.display_visible_to_viewer !== false && obj?.name && obj.name !== "Hidden Card" ? [obj] : [];
  });
}

/** The top card of the player's own library while the player may see it, alone or with everybody. No other card of it. */
export function topCardSeenBy(gameState: GameState | null, viewer: PlayerId): GameObject | null {
  const top = getPlayerZoneIds(gameState, "library", viewer).at(0);
  return top !== undefined && isLibraryCardRevealedToViewer(gameState, top, viewer) ? gameState?.objects[top] ?? null : null;
}
