import type { GameObject, GameState, PlayerId } from "../../adapter/types.ts";
import type { GroupedPermanent } from "../../viewmodel/battlefieldProps.ts";
import { publicName } from "../../viewmodel/cardProps.ts";
import { boardView, isCreature, isLand, pilesOf } from "./tableRows.ts";

export interface BoardSummary {
  lands: number;
  /** The lands by name, in the order in which the names came into play. */
  landNames: { name: string; count: number }[];
  /** Every other permanent. */
  others: number;
}

/** What an opponent's line says about the permanents: the lands by name, and how many others there are. */
export function boardSummary(gameState: GameState | null, playerId: PlayerId): BoardSummary {
  const { permanents } = boardView(gameState, playerId, false);
  const lands = permanents.filter(isLand);
  const counts = new Map<string, number>();
  for (const land of lands) counts.set(publicName(land), (counts.get(publicName(land)) ?? 0) + 1);
  return {
    lands: lands.length,
    landNames: [...counts].map(([name, count]) => ({ name, count })),
    others: permanents.length - lands.length,
  };
}

/** Every permanent of an opponent as piles of equal cards: creatures first, lands last. Attached cards are among them. */
export function opponentPiles(
  gameState: GameState | null,
  playerId: PlayerId,
  showOwnerPrintings: boolean,
): GroupedPermanent[] {
  const view = boardView(gameState, playerId, showOwnerPrintings);
  const place = (object: GameObject) => (isCreature(object) ? 0 : isLand(object) ? 2 : 1);
  return [0, 1, 2].flatMap((wanted) => pilesOf(view, view.permanents.filter((object) => place(object) === wanted), "hidden"));
}
