import { memo, type MouseEvent } from "react";
import { useTranslation } from "react-i18next";

import type { GameObject } from "../../adapter/types.ts";
import { useHorizontalScroll } from "../../hooks/useHorizontalScroll.ts";
import { usePerspectivePlayerId } from "../../hooks/usePlayerId.ts";
import { TableHandCard } from "./HandCard.tsx";
import { useHeldCardPlay, useHeldCards, type HandSource } from "./heldCards.ts";
import { ScrollHints } from "./ScrollHints.tsx";
import { showCard } from "./useCardPointing.ts";

/** What the player holds, and what can be played as if it were held. One click plays a card. */
export const YourHand = memo(function YourHand() {
  const { t } = useTranslation("game");
  const viewer = usePerspectivePlayerId();
  const cards = useHeldCards(viewer);
  const playOf = useHeldCardPlay(viewer);
  const scroller = useHorizontalScroll<HTMLElement>({ drag: false });

  const press = (card: GameObject, source: HandSource, event: MouseEvent) => {
    // The second click of a double click: by then the next card may have moved up under the pointer.
    if (event.detail > 1) return;
    const { play, playable } = playOf(source);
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
              playable={playOf(source).playable(card.id)}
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
