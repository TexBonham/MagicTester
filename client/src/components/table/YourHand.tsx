// Stand-in until Task 5: the names of the cards in the player's hand.
import { memo } from "react";
import { useTranslation } from "react-i18next";

import { usePerspectivePlayerId } from "../../hooks/usePlayerId.ts";
import { useGameStore } from "../../stores/gameStore.ts";
import type { TableDensity } from "./tableDensity.ts";
import { tileColors } from "./tableTheme.ts";

export interface YourHandProps {
  density: TableDensity;
}

export const YourHand = memo(function YourHand(_props: YourHandProps) {
  const { t } = useTranslation("game");
  const viewer = usePerspectivePlayerId();
  const gameState = useGameStore((s) => s.gameState);
  const cards = (gameState?.players[viewer]?.hand ?? []).map((id) => gameState!.objects[id]).filter(Boolean);
  return (
    <section
      aria-label={t("solo.table.sections.hand")}
      data-player-hand=""
      className="flex h-(--table-hand) flex-none gap-2 overflow-x-auto"
    >
      {cards.map((card) => (
        <div
          key={card.id}
          className="w-[122px] flex-none rounded-lg px-[7px] py-1.5 font-table-card text-sm/[15px] font-semibold"
          style={{ background: tileColors(card).paper }}
        >
          {card.name}
        </div>
      ))}
    </section>
  );
});
