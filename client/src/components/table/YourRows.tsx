import { memo, useLayoutEffect, useMemo, useRef } from "react";
import { useTranslation } from "react-i18next";

import { usePerspectivePlayerId } from "../../hooks/usePlayerId.ts";
import { useGameStore } from "../../stores/gameStore.ts";
import { usePreferencesStore } from "../../stores/preferencesStore.ts";
import type { GroupedPermanent } from "../../viewmodel/battlefieldProps.ts";
import { CardTile } from "./CardTile.tsx";
import { ScrollHints } from "./ScrollHints.tsx";
import { boardView, cardsIn, emblemPiles, tableRows } from "./tableRows.ts";
import { pileKeys, useSplitPiles, type Asking } from "./useSplitPiles.ts";

export interface YourRowsProps {
  /** Told how many piles each row holds, whenever that changes. */
  onPiles: (pilesPerRow: readonly number[]) => void;
}

/** The player's permanents: who can attack, who can't, everything else, and the lands. Always in this order. */
export const YourRows = memo(function YourRows({ onPiles }: YourRowsProps) {
  const { t } = useTranslation("game");
  const viewer = usePerspectivePlayerId();
  const gameState = useGameStore((s) => s.gameState);
  const showOwnerPrintings = usePreferencesStore((s) => s.showOwnerPrintings);
  const combatReady = gameState?.derived?.combat_ready;
  const { split, asking } = useSplitPiles();
  const found = useMemo(
    () => tableRows(boardView(gameState, viewer, showOwnerPrintings), combatReady),
    [combatReady, gameState, showOwnerPrintings, viewer],
  );
  const { ready, waiting, others, lands } = useMemo(() => ({
    ready: split(found.ready), waiting: split(found.waiting), others: split(found.others), lands: split(found.lands),
  }), [found, split]);
  const emblems = useMemo(() => emblemPiles(gameState, viewer), [gameState, viewer]);

  const creatures = (piles: readonly GroupedPermanent[]) => t("solo.table.creatures", { count: cardsIn(piles) });
  const attack = combatReady?.role === "Attack";
  const rows: RowProps[] = [
    // While the engine doesn't say who can fight, nobody is put into a row that would say it.
    ...(combatReady ? [{
      name: attack ? t("solo.table.rows.canAttack") : t("solo.table.rows.canBlock"), sum: creatures(ready), piles: ready,
    }] : []),
    {
      name: !combatReady ? t("solo.table.rows.creatures")
        : attack ? t("solo.table.rows.arrivedOrTapped") : t("solo.table.rows.tapped"),
      sum: creatures(waiting),
      piles: waiting,
    },
    {
      // An emblem is no permanent, so the sum has it apart.
      name: t("solo.table.rows.others"),
      sum: emblems.length === 0 ? String(cardsIn(others)) : t("solo.table.andEmblems", { cards: cardsIn(others), count: cardsIn(emblems) }),
      piles: [...others, ...emblems],
    },
    {
      name: t("solo.table.rows.lands"),
      sum: lands.length === 0 ? t("solo.table.noLands") : t("solo.table.landsReady", { ready: found.readyLands, all: cardsIn(lands) }),
      piles: lands,
    },
  ];
  const piles = rows.map((row) => row.piles.length).join();
  useLayoutEffect(() => onPiles(piles.split(",").map(Number)), [onPiles, piles]);

  const area = useRef<HTMLElement>(null);
  const hint = ({ name, sum }: RowProps) => ({ label: `${t("solo.table.show", { name })}, ${sum}`, text: name, detail: sum });
  return (
    <div className="relative flex min-h-(--table-rows-min) flex-1 flex-col">
      <section
        ref={area}
        aria-label={t("solo.table.sections.permanents")}
        // The scrollbar stands in the gap beside the rows, so that they hold as many cards with it as without.
        className="thin-scrollbar -mr-2.5 min-h-0 flex-1 overflow-y-auto overflow-x-hidden"
      >
        <div className="flex w-(--table-rows-width) flex-col gap-(--table-row-gap)">
          {rows.map((row, index) => <Row key={row.name} {...row} asking={asking} shaded={index % 2 === 0} />)}
        </div>
      </section>
      <ScrollHints area={area} axis="y" before={hint(rows[0])} after={hint(rows[rows.length - 1])} />
    </div>
  );
});

interface RowProps {
  name: string;
  sum: string;
  piles: readonly GroupedPermanent[];
}

function Row({ name, sum, piles, asking, shaded }: RowProps & { asking: Asking; shaded: boolean }) {
  const keys = pileKeys(piles);
  return (
    <div
      role="group"
      aria-label={name}
      className={`flex flex-none gap-2 rounded-md py-(--table-row-pad) pr-2 ${shaded ? "bg-table-panel" : "bg-table-row"}`}
    >
      <div className="w-[104px] flex-none pl-3 pt-1">
        <div className="font-semibold leading-[1.2] hyphens-auto [overflow-wrap:anywhere]">{name}</div>
        <div className="mt-1 text-[13px] text-table-quiet">{sum}</div>
      </div>
      <div className="flex min-h-(--table-tile) min-w-0 flex-1 flex-wrap gap-(--table-tile-gap)">
        {piles.map((pile, index) => <CardTile key={keys[index]} pile={pile} asking={asking} />)}
      </div>
    </div>
  );
}
