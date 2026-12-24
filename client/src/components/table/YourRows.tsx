// Stand-in until Task 5: the player's permanents in four rows, only to look at.
import { memo, useLayoutEffect, useMemo } from "react";
import { useTranslation } from "react-i18next";

import { usePerspectivePlayerId } from "../../hooks/usePlayerId.ts";
import { useGameStore } from "../../stores/gameStore.ts";
import { usePreferencesStore } from "../../stores/preferencesStore.ts";
import { buildPlayerBattlefieldView } from "../../viewmodel/gameStateView.ts";
import { CardTile } from "./CardTile.tsx";
import type { TableDensity } from "./tableDensity.ts";

export interface YourRowsProps {
  density: TableDensity;
  /** Told how many piles each row holds, whenever that changes. */
  onPiles: (pilesPerRow: readonly number[]) => void;
}

export const YourRows = memo(function YourRows({ onPiles }: YourRowsProps) {
  const { t } = useTranslation("game");
  const viewer = usePerspectivePlayerId();
  const gameState = useGameStore((s) => s.gameState);
  const showOwnerPrintings = usePreferencesStore((s) => s.showOwnerPrintings);
  const rows = useMemo(() => {
    const view = buildPlayerBattlefieldView(gameState, viewer, showOwnerPrintings);
    return [view.creatures, [], [...view.planeswalkers, ...view.support, ...view.other], view.lands];
  }, [gameState, showOwnerPrintings, viewer]);
  const piles = rows.map((row) => row.length).join();
  useLayoutEffect(() => onPiles(piles.split(",").map(Number)), [onPiles, piles]);

  return (
    <section
      aria-label={t("solo.table.sections.permanents")}
      className="flex min-h-0 flex-1 flex-col gap-(--table-row-gap) overflow-y-auto"
    >
      {rows.map((row, index) => (
        <div
          key={index}
          className={`flex flex-none gap-2 rounded-md py-(--table-row-pad) pl-28 pr-2 ${index % 2 === 0 ? "bg-table-panel" : "bg-table-row"}`}
        >
          <div className="flex min-h-(--table-tile) min-w-0 flex-1 flex-wrap gap-(--table-tile-gap)">
            {row.map((pile) => <CardTile key={pile.ids[0]} pile={pile} />)}
          </div>
        </div>
      ))}
    </section>
  );
});
