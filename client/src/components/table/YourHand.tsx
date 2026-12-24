import { memo, useMemo, type MouseEvent } from "react";
import { useTranslation } from "react-i18next";

import type { GameObject, GameState, ObjectId, PlayerId } from "../../adapter/types.ts";
import { useCommanderPlay } from "../../game/board/useCommanderPlay.ts";
import { useHandPlay } from "../../game/board/useHandPlay.ts";
import { useCastableZoneObjects } from "../../hooks/useCastableZoneObjects.ts";
import { useHorizontalScroll } from "../../hooks/useHorizontalScroll.ts";
import { usePerspectivePlayerId } from "../../hooks/usePlayerId.ts";
import { useGameStore } from "../../stores/gameStore.ts";
import { commandZoneLeaders } from "../../viewmodel/commanderColumn.ts";
import { pendingCastObjectId, stillPendingCastId } from "../../viewmodel/pendingCast.ts";
import { TableHandCard, type HandSource } from "./HandCard.tsx";
import { ScrollHints } from "./ScrollHints.tsx";
import type { TableDensity } from "./tableDensity.ts";
import { showCard } from "./useCardPointing.ts";

export interface YourHandProps {
  density: TableDensity;
}

/** The commander, the hand, and what can be played from the graveyard or from exile. One click plays a card. */
export const YourHand = memo(function YourHand(_props: YourHandProps) {
  const { t } = useTranslation("game");
  const viewer = usePerspectivePlayerId();
  const cards = useHeldCards(viewer);
  const hand = useHandPlay();
  const commander = useCommanderPlay(viewer);
  const scroller = useHorizontalScroll<HTMLElement>({ drag: false });

  const press = (card: GameObject, source: HandSource, event: MouseEvent) => {
    // The second click of a double click: by then the next card may have moved up under the pointer.
    if (event.detail > 1) return;
    const { play, playable } = source === "command" ? commander : hand;
    if (playable(card.id)) play(card.id);
    else showCard(card.id);
  };

  const more = { label: t("solo.table.moreCards") };
  return (
    <div className="relative h-(--table-hand) flex-none">
      <section
        ref={scroller}
        aria-label={t("solo.table.sections.hand")}
        data-player-hand=""
        className="thin-scrollbar h-full overflow-x-auto overflow-y-hidden"
      >
        <div className="flex h-full w-max min-w-full gap-2">
          {cards.map(({ card, source }) => (
            <TableHandCard
              key={card.id}
              card={card}
              source={source}
              playable={(source === "command" ? commander : hand).playable(card.id)}
              onPress={(pressed, event) => press(pressed, source, event)}
            />
          ))}
          {cards.length === 0 && <p className="m-auto text-table-quiet">{t("solo.table.emptyHand")}</p>}
        </div>
      </section>
      <ScrollHints area={scroller} axis="x" before={more} after={more} />
    </div>
  );
});

function useHeldCards(viewer: PlayerId): { card: GameObject; source: HandSource }[] {
  const gameState = useGameStore((s) => s.gameState);
  // The card that is being cast is on the stack already, also where the engine still counts it to its zone.
  const targeted = useGameStore((s) => stillPendingCastId(s.waitingFor));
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
    ];
  }, [exile, gameState, graveyard, targeted, viewer]);
}

function handOf(gameState: GameState | null, viewer: PlayerId): GameObject[] {
  const held: readonly ObjectId[] = gameState?.players[viewer]?.hand ?? [];
  return held.flatMap((id) => gameState!.objects[id] ?? []);
}
