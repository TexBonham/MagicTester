import { memo, useEffect, useMemo, useRef } from "react";
import { useTranslation } from "react-i18next";

import type { ManaType, ManaUnit, PlayerId } from "../../adapter/types.ts";
import { usePlayerTarget } from "../../game/board/usePlayerTarget.ts";
import { formatLifeReadout, lifeReadout } from "../../hooks/useDisplayedLife.ts";
import { usePerspectivePlayerId } from "../../hooks/usePlayerId.ts";
import { usePlayerDesignations } from "../../hooks/usePlayerDesignations.ts";
import { useGameStore } from "../../stores/gameStore.ts";
import { groupManaPoolUnits, manaGroupTooltip } from "../../viewmodel/manaPoolGroups.ts";
import { shortName, usePlayerFacts, useWholeGameFacts, type GameFact } from "./playerFacts.ts";
import { factPointing, leaveFact } from "./pointedFact.ts";
import { ScrollHints } from "./ScrollHints.tsx";
import { useSeatNames } from "./seatNames.ts";
import { EDGE, FOCUS_RING } from "./tableTheme.ts";
import { ZONES } from "./choosable.ts";
import { ZoneButton, type ViewZone } from "./ZoneButton.tsx";

const MANA: Record<ManaType, { color: string; letter: string }> = {
  White: { color: "#efe6c2", letter: "W" },
  Blue: { color: "#4f9bd9", letter: "U" },
  Black: { color: "#9c8fae", letter: "B" },
  Red: { color: "#e0705c", letter: "R" },
  Green: { color: "#57b36f", letter: "G" },
  Colorless: { color: "#b9c2cb", letter: "C" },
};

/** The player's own line: life, mana, what else counts, the three zones, and the commander. */
export const YourLine = memo(function YourLine({ onViewZone }: { onViewZone: ViewZone }) {
  const { t } = useTranslation("game");
  const playerId = usePerspectivePlayerId();
  const name = useSeatNames()(playerId);
  const target = usePlayerTarget(playerId);
  const life = useGameStore((s) => formatLifeReadout(lifeReadout(s.gameState, playerId)));
  const ofPlayer = usePlayerFacts(playerId);
  const facts = [...ofPlayer, ...useWholeGameFacts()];
  const scroller = useRef<HTMLDivElement>(null);
  const more = { label: t("solo.table.moreOfLine") };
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
      className="flex h-(--table-line) flex-none items-center gap-6 whitespace-nowrap rounded-md bg-table-panel pr-3 max-[1400px]:gap-3.5"
    >
      <div className="flex h-full flex-none items-center gap-6 pl-3 max-[1400px]:gap-3.5">
        {target ? (
          <button
            type="button"
            onClick={(event) => { if (event.detail < 2) target.choose(); }}
            aria-label={`${name}, ${life} ${lifeWord}, ${t("solo.table.canBeChosen")}`}
            style={{ boxShadow: `inset 0 0 0 2px ${EDGE.aimed}` }}
            className={`-ml-3 flex h-full cursor-pointer items-center gap-6 rounded-md bg-table-aimed-ground px-3 max-[1400px]:gap-3.5 ${FOCUS_RING}`}
          >
            {nameAndLife}
            {/* In a narrow window the edge says it alone, as on a card. */}
            <span className="font-semibold max-[1280px]:hidden" style={{ color: EDGE.aimed }}>{t("solo.table.canBeChosen")}</span>
          </button>
        ) : nameAndLife}
        <Mana playerId={playerId} />
      </div>
      {/* The facts that there is no room for are scrolled here; what stands beside them always stays in sight. */}
      <div className={`relative h-full flex-1 ${facts.length > 0 ? "min-w-32" : "min-w-0"}`}>
        <div ref={scroller} className="thin-scrollbar h-full overflow-x-auto overflow-y-hidden rounded-md">
          <div className="flex h-full w-max min-w-full items-center gap-6 max-[1400px]:gap-3.5">
            {facts.map((fact, index) => <Fact key={`${fact.text} ${index}`} fact={fact} />)}
          </div>
        </div>
        <ScrollHints area={scroller} axis="x" before={more} after={more} />
      </div>
      <div className="-mr-3 flex h-full flex-none items-stretch max-[1400px]:-mr-1.5">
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

/** A fact in words. One that needs an explanation is a button, which shows it in the preview and has it in its name. */
function Fact({ fact }: { fact: GameFact }) {
  const { text } = fact;
  const button = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    // A finger that tapped it is gone before the click shows it, so the next press elsewhere is what leaves it.
    const press = (event: PointerEvent) => {
      if (!button.current?.contains(event.target as Node)) leaveFact(text);
    };
    document.addEventListener("pointerdown", press, true);
    return () => {
      document.removeEventListener("pointerdown", press, true);
      // When the fact is over, nobody leaves it.
      leaveFact(text);
    };
  }, [text]);
  if (!fact.why) return <span className="flex-none font-semibold">{fact.text}</span>;
  return (
    <button
      ref={button}
      type="button"
      {...factPointing(fact)}
      aria-label={`${fact.text}. ${fact.why}`}
      className={`h-full flex-none cursor-pointer rounded-sm font-semibold hover:underline ${FOCUS_RING}`}
    >
      {fact.text}
    </button>
  );
}

const NO_MANA: ManaUnit[] = [];

function Mana({ playerId }: { playerId: PlayerId }) {
  const { t } = useTranslation("game");
  const units = useGameStore((s) => s.gameState?.players[playerId]?.mana_pool.mana ?? NO_MANA);
  const unbounded = usePlayerDesignations(playerId).unboundedFamilies.some(({ family }) => family === "mana");
  const groups = useMemo(() => groupManaPoolUnits(units), [units]);
  if (groups.length === 0 && !unbounded) return null;
  return (
    <div className="flex items-center gap-4 max-[1400px]:gap-2">
      {groups.map((group, index) => {
        const count = group.pipIds.length;
        const mana = t(`solo.table.mana.${group.color}`, { count });
        const limit = manaGroupTooltip((key, options) => t(key, options), group);
        const inWords = limit ? t("solo.table.mana.limited", { mana, limit }) : mana;
        const { color, letter } = MANA[group.color];
        // The mana always stays in sight. Several kinds in words, or what one can't pay for, would take the room of the rest.
        return groups.length > 1 || limit ? (
          <span key={index} data-mana={group.color} title={inWords} className="flex-none">
            <span className="sr-only">{inWords}</span>
            <span aria-hidden className="flex items-center gap-1.5">
              <span
                className="flex size-5 items-center justify-center rounded-full text-[13px] font-bold text-table-page"
                style={{ background: color }}
              >
                {letter}
              </span>
              <strong className="font-semibold tabular-nums">{count}{limit && "*"}</strong>
            </span>
          </span>
        ) : (
          <span key={index} data-mana={group.color} className="flex items-center gap-2">
            <span aria-hidden className="size-3.5 flex-none rounded-full" style={{ background: color }} />
            <strong className="font-semibold">{mana}</strong>
          </span>
        );
      })}
      {unbounded && <strong className="font-semibold">{t("badges.unboundedManaPoolMarker")}</strong>}
    </div>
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
    const text = commanders.length === 1
      ? t(`solo.table.commander.${castsKey(count)}`, { count })
      : t(`solo.table.namedCommander.${castsKey(count)}`, { count, name: shortName(name) });
    // In a narrow window this gives way, not the zones.
    return <span key={id} title={text} className="min-w-0 truncate text-table-soft">{text}</span>;
  });
}
