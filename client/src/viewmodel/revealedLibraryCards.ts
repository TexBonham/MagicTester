import type { GameObject, GameState } from "../adapter/types.ts";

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
