import { useCallback } from "react";
import { useTranslation } from "react-i18next";

import type { ObjectId } from "../../adapter/types.ts";
import { useGameStore } from "../../stores/gameStore.ts";
import { useUiStore } from "../../stores/uiStore.ts";
import { isOpenlyNamed } from "../../viewmodel/cardProps.ts";
import type { LogTimelineRow } from "../../viewmodel/logFormatting.ts";
import { segmentsToPlainText } from "../../viewmodel/logSearch.ts";
import { LogEntry } from "./LogEntry.tsx";
import { CATEGORY_LABEL_KEYS } from "./logCategoryLabels.ts";

interface LogTimelineProps {
  /** What `timelineRows` returns. */
  rows: LogTimelineRow[];
  /** Whether each entry's category is only spoken, or shown as well. */
  categories?: "spoken" | "shown";
}

/** The rows of the game log: its entries, and a line where a turn or step begins. */
export function LogTimeline({ rows, categories = "spoken" }: LogTimelineProps) {
  const { t } = useTranslation("game");
  const inspectObjectSticky = useUiStore((s) => s.inspectObjectSticky);
  const inspectLogCardSticky = useCallback(
    (objectId: ObjectId, cardName: string, pointerType?: string) => {
      // The entry names a card at one moment. If its object is hidden or another card by now, the name opens the card it names.
      const object = useGameStore.getState().gameState?.objects[objectId];
      // An entry about a face-down card names nothing, so it opens the object itself.
      const target = !object || !cardName || isOpenlyNamed(object, cardName) ? objectId : cardName;
      inspectObjectSticky(target, cardName || undefined, "cursor", cardName || undefined, undefined, undefined, pointerType);
    },
    [inspectObjectSticky],
  );

  return rows.map((row) => row.type === "entry" ? (
    <LogEntry
      key={row.entry.seq}
      entry={row.entry}
      categoryLabel={t(CATEGORY_LABEL_KEYS[row.entry.category])}
      showCategoryLabel={categories === "shown"}
      onInspectObjectSticky={inspectLogCardSticky}
    />
  ) : (
    <div
      key={`divider-${row.divider.seq}`}
      data-boundary={row.divider.turnSegments ? "Turn" : row.divider.boundary}
      className={row.divider.turnSegments
        ? "my-3 rounded-md border-y border-cyan-700/70 bg-cyan-950/35 px-2 py-2 text-center text-xs font-bold uppercase tracking-[0.14em] text-cyan-100 shadow-sm"
        : "my-2 border-y border-gray-700/80 bg-gray-800/30 px-2 py-1.5 text-center text-[11px] font-semibold uppercase tracking-wider text-gray-300"}
    >
      {row.divider.turnSegments
        ? `${segmentsToPlainText(row.divider.turnSegments)} · `
        : row.divider.turn > 0 && `${t("log.turnChip", { turn: row.divider.turn })} · `}
      {t(`phaseName.${row.divider.phase}`)}
    </div>
  ));
}
