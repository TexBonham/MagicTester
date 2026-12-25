import { useMemo } from "react";

import type { GameObject, GameState, LegalActionsResult, ObjectId, PlayerId } from "../../adapter/types.ts";
import { useCommanderPlay } from "../../game/board/useCommanderPlay.ts";
import { useHandPlay } from "../../game/board/useHandPlay.ts";
import { useCastableZoneObjects } from "../../hooks/useCastableZoneObjects.ts";
import { useGameStore } from "../../stores/gameStore.ts";
import { zoneSurfaceActionsForObject } from "../../viewmodel/cardActionChoice.ts";
import { commandZoneLeaders } from "../../viewmodel/commanderColumn.ts";
import { pendingCastObjectId, stillPendingCastId } from "../../viewmodel/pendingCast.ts";
import { topCardSeenBy } from "../../viewmodel/revealedLibraryCards.ts";

/** Where a card of the hand really lies. */
export type HandSource = "command" | "hand" | "graveyard" | "exile" | "library";

export interface HeldCard {
  card: GameObject;
  source: HandSource;
}

/** The commander, the hand, and what can be played from the graveyard, from exile or from the top of the library. */
export function useHeldCards(viewer: PlayerId): HeldCard[] {
  const gameState = useGameStore((s) => s.gameState);
  // The card that is being cast is on the stack already, also where the engine still counts it to its zone.
  const targeted = useGameStore((s) => stillPendingCastId(s.waitingFor));
  const actions = useGameStore((s) => s.legalActionsByObject);
  const graveyard = useCastableZoneObjects("graveyard", viewer);
  const exile = useCastableZoneObjects("exile", viewer);
  return useMemo(() => {
    const beingCast = pendingCastObjectId(gameState);
    const from = (source: HandSource, cards: readonly GameObject[]) =>
      cards.filter(({ id }) => id !== targeted && id !== beingCast).map((card) => ({ card, source }));
    return [
      ...from("command", gameState ? commandZoneLeaders(gameState, viewer) : []),
      ...from("hand", handOf(gameState, viewer)),
      ...from("graveyard", graveyard),
      ...from("exile", exile),
      ...from("library", playableTopCard(gameState, actions, viewer)),
    ];
  }, [actions, exile, gameState, graveyard, targeted, viewer]);
}

function handOf(gameState: GameState | null, viewer: PlayerId): GameObject[] {
  const held: readonly ObjectId[] = gameState?.players[viewer]?.hand ?? [];
  return held.flatMap((id) => gameState!.objects[id] ?? []);
}

/** With Oracle of Mul Daya, or with Mystic Forge, which shows the card to its player alone. */
function playableTopCard(
  gameState: GameState | null, actions: LegalActionsResult["legalActionsByObject"], viewer: PlayerId,
): GameObject[] {
  const top = topCardSeenBy(gameState, viewer);
  return top && zoneSurfaceActionsForObject(actions, top, top.id).length > 0 ? [top] : [];
}

/** How the cards of each source are played, and whether they can be now. */
export function useHeldCardPlay(viewer: PlayerId) {
  const hand = useHandPlay();
  const commander = useCommanderPlay(viewer);
  return (source: HandSource) => (source === "command" ? commander : hand);
}

/** Every card that the player holds, or could play as if it were held, and that can be played now. */
export function usePlayableCards(viewer: PlayerId): ObjectId[] {
  const playOf = useHeldCardPlay(viewer);
  return useHeldCards(viewer).flatMap(({ card, source }) => (playOf(source).playable(card.id) ? [card.id] : []));
}
