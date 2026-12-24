import { memo, useMemo, useState, type PointerEvent } from "react";
import { useTranslation } from "react-i18next";

import type { GameLogEntry, LogSegment, ObjectId, PlayerId } from "../../adapter/types.ts";
import { useClickPointerType } from "../../hooks/useClickPointerType.ts";
import { useInspectHoverProps } from "../../hooks/useInspectHoverProps.ts";
import { usePlayerId } from "../../hooks/usePlayerId.ts";
import { useGameStore } from "../../stores/gameStore.ts";
import { useUiStore } from "../../stores/uiStore.ts";
import { latestEntries, logTurns, whoAndWhat } from "./logTurns.ts";
import { useSeatNames } from "./seatNames.ts";
import { FOCUS_RING } from "./tableTheme.ts";

/** So many entries are drawn at first, and with each press of "Show older entries". A long game has thousands. */
const PART = 200;

type HoverProps = ReturnType<typeof useInspectHoverProps>;
type NameOf = (playerId: PlayerId) => string;

/** What happened, the latest first; each turn's line stands above its entries. It has the room that box and stack leave. */
export const TableLog = memo(function TableLog() {
  const { t } = useTranslation("game");
  const me = usePlayerId();
  const nameOf = useSeatNames();
  const shortNameOf = useSeatNames("short");
  const hoverProps = useInspectHoverProps();
  const log = useGameStore((s) => s.logHistory);
  const [count, setCount] = useState(PART);
  const turns = useMemo(() => logTurns(log), [log]);
  const shown = useMemo(() => latestEntries(turns, count), [count, turns]);
  const hasMore = turns.reduce((sum, { entries }) => sum + entries.length, 0) > count;
  return (
    <div className="table-room min-h-0 flex-1">
      <section
        aria-label={t("solo.table.sections.log")}
        className="flex h-full flex-col rounded-md bg-table-panel py-3 pl-3.5 pr-1.5 text-[13px]/[1.35] table-room-short:hidden"
      >
        <h2 className="mb-2 flex-none text-sm/[1.35] font-semibold">{t("solo.table.sections.log")}</h2>
        <div className="thin-scrollbar flex min-h-0 flex-1 flex-col gap-2 overflow-y-auto pr-2">
          {turns.length === 0 && <p className="text-table-quiet">{t("solo.table.history.empty")}</p>}
          {shown.map(({ seq, owner, entries }) => (
            <div key={seq} className="flex flex-col gap-1.5">
              {owner !== null && (
                <h3 className="border-b border-table-edge pb-0.5 font-semibold text-table-soft">
                  {owner === me ? t("solo.table.history.yourTurn") : t("solo.table.turn.opponents", { name: nameOf(owner) })}
                </h3>
              )}
              <ol className="flex flex-col gap-1.5">
                {entries.map((entry) => <Line key={entry.seq} entry={entry} nameOf={nameOf} shortNameOf={shortNameOf} hoverProps={hoverProps} />)}
              </ol>
            </div>
          ))}
          {hasMore && (
            <button
              type="button"
              onClick={() => setCount(count + PART)}
              className={`min-h-10 flex-none cursor-pointer rounded-md border border-table-outline font-medium hover:bg-white/5 ${FOCUS_RING}`}
            >
              {t("solo.table.history.older")}
            </button>
          )}
        </div>
      </section>
    </div>
  );
});

interface LineProps {
  entry: GameLogEntry;
  nameOf: NameOf;
  shortNameOf: NameOf;
  hoverProps: HoverProps;
}

/** Entries stay the same objects, so that a new one draws only itself. */
const Line = memo(function Line({ entry, nameOf, shortNameOf, hoverProps }: LineProps) {
  const { who, what } = whoAndWhat(entry.segments);
  return (
    <li className="flex gap-2.5">
      <span className="w-11 flex-none text-table-quiet">{who !== null && shortNameOf(who)}</span>
      <span className="min-w-0 flex-1 text-table-text [overflow-wrap:anywhere]">
        {what.map((segment, index) => (
          <Segment key={index} segment={segment} surface={`log-${entry.seq}-${index}`} nameOf={nameOf} hoverProps={hoverProps} />
        ))}
      </span>
    </li>
  );
});

function Segment({ segment, surface, nameOf, hoverProps }: { segment: LogSegment; surface: string; nameOf: NameOf; hoverProps: HoverProps }) {
  switch (segment.type) {
    case "PlayerName":
      return nameOf(segment.value.player_id);
    case "CardName":
      return <CardName id={segment.value.object_id} name={segment.value.name} surface={surface} hoverProps={hoverProps} />;
    case "Text":
    case "Number":
    case "Mana":
    case "Zone":
    case "Keyword":
      return segment.value;
  }
}

/** A card's name, which shows the card in the preview while it is pointed at, and until later when it is pressed. */
function CardName({ id, name, surface, hoverProps }: { id: ObjectId; name: string; surface: string; hoverProps: HoverProps }) {
  const { handlers, takePointerType } = useClickPointerType();
  // Of a card that has left the game only the name is known.
  const target = () => (useGameStore.getState().gameState?.objects[id] ? id : name);
  return (
    <button
      type="button"
      {...hoverProps(name, surface)}
      {...handlers}
      onPointerEnter={(event: PointerEvent) => hoverProps(target(), surface).onPointerEnter(event)}
      onClick={(event) => useUiStore.getState().inspectObjectSticky(target(), 0, "cursor", name, undefined, undefined, takePointerType(event))}
      className={`cursor-pointer rounded-sm text-left font-semibold text-table-ink hover:underline ${FOCUS_RING}`}
    >
      {name}
    </button>
  );
}
