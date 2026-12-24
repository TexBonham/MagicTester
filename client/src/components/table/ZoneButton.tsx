import { useTranslation } from "react-i18next";

import type { PlayerId } from "../../adapter/types.ts";
import { useGameStore } from "../../stores/gameStore.ts";
import { getPlayerZoneIds } from "../../viewmodel/gameStateView.ts";
import { useChoosableIds } from "./choosable.ts";
import { EDGE, FOCUS_RING } from "./tableTheme.ts";

export const ZONES = ["library", "graveyard", "exile"] as const;
export type TableZone = (typeof ZONES)[number];
/** Opens the window with a player's cards in that zone. The button gets the focus back when it closes. */
export type ViewZone = (zone: TableZone, playerId: PlayerId, launcher?: HTMLButtonElement) => void;

interface ZoneButtonProps {
  zone: TableZone;
  playerId: PlayerId;
  onViewZone: ViewZone;
  className: string;
}

/** A player's library, graveyard or exile: its name and how many cards it holds. */
export function ZoneButton({ zone, playerId, onViewZone, className }: ZoneButtonProps) {
  const { t } = useTranslation("game");
  const choosable = useChoosableIds();
  const cards = useGameStore((s) => getPlayerZoneIds(s.gameState, zone, playerId).length);
  const offersCard = useGameStore((s) =>
    choosable.size > 0 && getPlayerZoneIds(s.gameState, zone, playerId).some((id) => choosable.has(id)));
  const name = t(`solo.table.${zone}`, { count: cards });
  return (
    <button
      type="button"
      {...{ [`data-${zone}-pile`]: playerId }}
      onClick={(event) => onViewZone(zone, playerId, event.currentTarget)}
      aria-haspopup="dialog"
      aria-label={offersCard ? `${name}, ${t("solo.table.canBeChosen")}` : name}
      title={offersCard ? t("solo.table.canBeChosen") : undefined}
      style={offersCard ? { boxShadow: `inset 0 0 0 2px ${EDGE.aimed}` } : undefined}
      className={`cursor-pointer rounded-md text-table-soft hover:bg-white/5 hover:text-table-ink ${FOCUS_RING} ${className}`}
    >
      {name}
    </button>
  );
}
