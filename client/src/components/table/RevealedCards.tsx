import { Fragment, useMemo } from "react";
import { useTranslation } from "react-i18next";

import type { GameObject } from "../../adapter/types.ts";
import { useInspectHoverProps } from "../../hooks/useInspectHoverProps.ts";
import { usePerspectivePlayerId } from "../../hooks/usePlayerId.ts";
import { useGameStore } from "../../stores/gameStore.ts";
import { revealedLibraryCards, topCardSeenBy } from "../../viewmodel/revealedLibraryCards.ts";
import { CardNameButton } from "./CardNameButton.tsx";
import { useTileWords } from "./tileWords.ts";

/**
 * The cards of the libraries that lie face up, such as the top one with Oracle of Mul Daya, and the player's own top card
 * where only the player may look at it, as with Mystic Forge.
 */
export function RevealedCards() {
  const { t } = useTranslation("game");
  const viewer = usePerspectivePlayerId();
  const gameState = useGameStore((s) => s.gameState);
  const revealed = useMemo(() => revealedLibraryCards(gameState), [gameState]);
  const top = topCardSeenBy(gameState, viewer);
  return (
    <>
      {revealed.length > 0 && <CardsInSight title={t("solo.table.decide.revealed")} cards={revealed} />}
      {top && !revealed.includes(top) && <CardsInSight title={t("solo.table.decide.topOfLibrary")} cards={[top]} />}
    </>
  );
}

function CardsInSight({ title, cards }: { title: string; cards: readonly GameObject[] }) {
  const hoverProps = useInspectHoverProps();
  const { nameOf } = useTileWords();
  return (
    <p className="flex-none text-table-soft">
      {`${title}: `}
      {cards.map((card, index) => (
        <Fragment key={card.id}>
          {index > 0 && ", "}
          <CardNameButton id={card.id} name={nameOf(card)} surface={`revealed-${card.id}`} hoverProps={hoverProps} />
        </Fragment>
      ))}
    </p>
  );
}
