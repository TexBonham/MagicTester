import { memo, useMemo } from "react";
import { useTranslation } from "react-i18next";

import type { ManaType, ManaUnit, PlayerId } from "../../adapter/types.ts";
import { usePlayerTarget } from "../../game/board/usePlayerTarget.ts";
import { formatLifeReadout, lifeReadout } from "../../hooks/useDisplayedLife.ts";
import { usePerspectivePlayerId } from "../../hooks/usePlayerId.ts";
import { usePlayerDesignations } from "../../hooks/usePlayerDesignations.ts";
import { useGameStore } from "../../stores/gameStore.ts";
import { groupManaPoolUnits, manaGroupTooltip } from "../../viewmodel/manaPoolGroups.ts";
import { shortName, usePlayerFacts } from "./playerFacts.ts";
import { useSeatNames } from "./seatNames.ts";
import { EDGE, FOCUS_RING } from "./tableTheme.ts";
import { ZONES, ZoneButton, type ViewZone } from "./ZoneButton.tsx";

const MANA_DOT: Record<ManaType, string> = {
  White: "#efe6c2",
  Blue: "#4f9bd9",
  Black: "#8d7f9e",
  Red: "#e0705c",
  Green: "#57b36f",
  Colorless: "#b9c2cb",
};

/** The player's own line: life, mana, what else counts, the three zones, and the commander. */
export const YourLine = memo(function YourLine({ onViewZone }: { onViewZone: ViewZone }) {
  const { t } = useTranslation("game");
  const playerId = usePerspectivePlayerId();
  const name = useSeatNames()(playerId);
  const target = usePlayerTarget(playerId);
  const life = useGameStore((s) => formatLifeReadout(lifeReadout(s.gameState, playerId)));
  const facts = usePlayerFacts(playerId);
  const lifeWord = t("solo.table.life");
  const nameAndLife = (
    <>
      <span className="font-semibold">{name}</span>
      <span className="flex items-baseline gap-1.5">
        <strong data-life-total={playerId} className="text-[22px]/[1.35] font-semibold tabular-nums">{life}</strong>
        <span className="text-[13px] text-table-quiet">{lifeWord}</span>
      </span>
    </>
  );
  return (
    <section
      aria-label={name}
      data-player-hud={playerId}
      data-testid={`player-area-${playerId}`}
      className="thin-scrollbar flex h-(--table-line) flex-none items-center gap-6 overflow-x-auto overflow-y-hidden whitespace-nowrap rounded-md bg-table-panel px-3 max-[1400px]:gap-3.5"
    >
      {target ? (
        <button
          type="button"
          onClick={target.choose}
          aria-label={`${name}, ${life} ${lifeWord}, ${t("solo.table.canBeChosen")}`}
          style={{ boxShadow: `inset 0 0 0 2px ${EDGE.aimed}` }}
          className={`-mx-3 flex h-full cursor-pointer items-center gap-6 rounded-md max-[1400px]:gap-3.5 bg-table-aimed-ground px-3 ${FOCUS_RING}`}
        >
          {nameAndLife}
          <span className="font-semibold" style={{ color: EDGE.aimed }}>{t("solo.table.canBeChosen")}</span>
        </button>
      ) : nameAndLife}
      <Mana playerId={playerId} />
      {facts.map((fact) => <span key={fact} className="font-semibold">{fact}</span>)}
      <span className="flex-1" />
      <div className="-mr-3 flex h-full items-stretch max-[1400px]:-mr-1.5">
        {ZONES.map((zone) => (
          <ZoneButton
            key={zone} zone={zone} playerId={playerId} onViewZone={onViewZone} className="px-3 max-[1400px]:px-1.5"
          />
        ))}
      </div>
      <Commanders playerId={playerId} />
    </section>
  );
});

const NO_MANA: ManaUnit[] = [];

function Mana({ playerId }: { playerId: PlayerId }) {
  const { t } = useTranslation("game");
  const units = useGameStore((s) => s.gameState?.players[playerId]?.mana_pool.mana ?? NO_MANA);
  const unbounded = usePlayerDesignations(playerId).unboundedFamilies.some(({ family }) => family === "mana");
  const groups = useMemo(() => groupManaPoolUnits(units), [units]);
  return (
    <>
      {groups.map((group, index) => {
        const mana = t(`solo.table.mana.${group.color}`, { count: group.pipIds.length });
        const limit = manaGroupTooltip((key, options) => t(key, options), group);
        return (
          <span key={index} className="flex items-center gap-2">
            <span aria-hidden className="size-3.5 flex-none rounded-full" style={{ background: MANA_DOT[group.color] }} />
            <strong className="font-semibold">{limit ? t("solo.table.mana.limited", { mana, limit }) : mana}</strong>
          </span>
        );
      })}
      {unbounded && <strong className="font-semibold">{t("badges.unboundedManaPoolMarker")}</strong>}
    </>
  );
}

function castsKey(count: number): "notCast" | "once" | "twice" | "times" {
  return (["notCast", "once", "twice"] as const)[count] ?? "times";
}

/** How often each of the player's commanders was cast from the command zone, which is what makes it dearer. */
function Commanders({ playerId }: { playerId: PlayerId }) {
  const { t } = useTranslation("game");
  const objects = useGameStore((s) => s.gameState?.objects);
  const casts = useGameStore((s) => s.gameState?.commander_cast_count);
  const commanders = useMemo(
    () => Object.values(objects ?? {}).filter((object) => object.is_commander && object.owner === playerId),
    [objects, playerId],
  );
  return commanders.map(({ id, name }) => {
    const count = casts?.[id] ?? 0;
    return (
      <span key={id} className="text-table-soft">
        {commanders.length === 1
          ? t(`solo.table.commander.${castsKey(count)}`, { count })
          : t(`solo.table.namedCommander.${castsKey(count)}`, { count, name: shortName(name) })}
      </span>
    );
  });
}
