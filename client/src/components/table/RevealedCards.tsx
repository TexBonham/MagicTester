import { Fragment, useMemo } from "react";
import { useTranslation } from "react-i18next";

import { useInspectHoverProps } from "../../hooks/useInspectHoverProps.ts";
import { useGameStore } from "../../stores/gameStore.ts";
import { revealedLibraryCards } from "../../viewmodel/revealedLibraryCards.ts";
import { CardNameButton } from "./CardNameButton.tsx";
import { useTileWords } from "./tileWords.ts";

/** The cards of the libraries that lie face up, such as the top one with Oracle of Mul Daya. */
export function RevealedCards() {
  const { t } = useTranslation("game");
  const hoverProps = useInspectHoverProps();
  const { nameOf } = useTileWords();
  const gameState = useGameStore((s) => s.gameState);
  const cards = useMemo(() => revealedLibraryCards(gameState), [gameState]);
  if (cards.length === 0) return null;
  return (
    <p className="flex-none text-table-soft">
      {`${t("solo.table.decide.revealed")}: `}
      {cards.map((card, index) => (
        <Fragment key={card.id}>
          {index > 0 && ", "}
          <CardNameButton id={card.id} name={nameOf(card)} surface={`revealed-${card.id}`} hoverProps={hoverProps} />
        </Fragment>
      ))}
    </p>
  );
}
