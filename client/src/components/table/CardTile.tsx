// Stand-in until Task 5: shows a pile, and does nothing when it is clicked.
import { memo } from "react";

import { useCardNameLocalizer } from "../../hooks/useCardNameLocalizer.ts";
import { useGameStore } from "../../stores/gameStore.ts";
import type { GroupedPermanent } from "../../viewmodel/battlefieldProps.ts";
import { tileColors } from "./tableTheme.ts";

/** One pile of equal permanents, wherever permanents are shown: the player's rows and an opponent's open row. */
export const CardTile = memo(function CardTile({ pile }: { pile: GroupedPermanent }) {
  const card = useGameStore((s) => s.gameState?.objects[pile.ids[0]]);
  const localizedName = useCardNameLocalizer();
  if (!card) return null;
  const { paper, art, ink } = tileColors(card);
  return (
    <div
      className="relative flex h-(--table-tile) w-(--table-tile-width) flex-none flex-col rounded-md border-2 border-transparent font-table-card"
      style={{
        background: paper,
        color: ink,
        boxShadow: pile.count > 1 ? `4px 4px 0 -1px var(--color-table-page), 5px 5px 0 0 ${art}` : undefined,
      }}
    >
      <span className={`line-clamp-2 pl-[7px] pt-px text-sm/[15px] font-semibold ${pile.count > 1 ? "pr-[30px]" : "pr-[7px]"}`}>
        {localizedName(pile.name)}
      </span>
      <span aria-hidden className="mx-1.5 min-h-0 flex-1 rounded-[3px]" style={{ background: art }} />
      <span className="flex h-[22px] flex-none items-center justify-end px-[7px] text-base font-bold tabular-nums">
        {card.power != null && card.toughness != null ? `${card.power}/${card.toughness}` : card.loyalty}
      </span>
      {pile.count > 1 && (
        <span className="absolute -right-1.5 -top-1.5 flex h-[26px] min-w-[30px] items-center justify-center rounded-xl bg-table-ink px-[7px] text-base font-bold text-table-page">
          ×{pile.count}
        </span>
      )}
    </div>
  );
});
