import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";

import { useNumberFormats } from "../../hooks/useNumberFormats";
import type { CardSummary } from "../../services/botRuns";
import { MoreButton, ResultSection } from "./ResultParts";

const FIRST_CARDS = 10;

type Direction = "ascending" | "descending";

/** Each column with the order that a first press gives: names from A, counts from the most, turns from the earliest. */
const COLUMNS = [
  { key: "card", first: "ascending", valueOf: (card: CardSummary) => card.card },
  { key: "drawn", first: "descending", valueOf: (card: CardSummary) => card.seen },
  { key: "played", first: "descending", valueOf: (card: CardSummary) => card.played },
  { key: "averageTurn", first: "ascending", valueOf: (card: CardSummary) => card.average_turn_played },
] as const satisfies readonly { key: string; first: Direction; valueOf: (card: CardSummary) => string | number | null }[];
type Column = (typeof COLUMNS)[number]["key"];

function compareBy(column: Column, direction: Direction) {
  const { valueOf } = COLUMNS.find(({ key }) => key === column)!;
  const sign = direction === "ascending" ? 1 : -1;
  return (one: CardSummary, other: CardSummary): number => {
    const byName = one.card.localeCompare(other.card);
    const [a, b] = [valueOf(one), valueOf(other)];
    // A card that was never played has no turn, and is last in both directions.
    if (a === null || b === null) return Number(a === null) - Number(b === null) || byName;
    return sign * (typeof a === "number" ? a - Number(b) : byName) || byName;
  };
}

/** Every card that was drawn, how often it was played and when. */
export function CardTable({ cards }: { cards: readonly CardSummary[] }) {
  const { t } = useTranslation("game");
  const { one, whole } = useNumberFormats();
  const [order, setOrder] = useState<{ column: Column; direction: Direction }>({ column: "card", direction: "ascending" });
  const [showsAll, setShowsAll] = useState(false);
  const sorted = useMemo(() => [...cards].sort(compareBy(order.column, order.direction)), [cards, order]);
  const shown = showsAll ? sorted : sorted.slice(0, FIRST_CARDS);

  const press = (column: Column, first: Direction) => setOrder(
    order.column !== column ? { column, direction: first }
      : { column, direction: order.direction === "ascending" ? "descending" : "ascending" },
  );

  return (
    <ResultSection title={t("bots.results.cards.title")}>
      <div className="overflow-x-auto">
        <table className="w-full text-left text-sm text-slate-200 tabular-nums">
          <thead className="text-xs text-slate-400">
            <tr>
              {COLUMNS.map(({ key, first }) => (
                <th
                  key={key}
                  scope="col"
                  aria-sort={order.column === key ? order.direction : "none"}
                  className="py-1 pr-4 align-bottom font-medium"
                >
                  <button
                    type="button"
                    onClick={() => press(key, first)}
                    className="inline-flex min-h-8 cursor-pointer items-center gap-1 rounded text-left hover:text-white focus-visible:outline-2 focus-visible:outline-white/40"
                  >
                    {t(`bots.results.cards.${key}`)}
                    {/* Its room is always there, so that nothing moves. */}
                    <span aria-hidden="true" className="w-2.5">
                      {order.column === key && (order.direction === "ascending" ? "↑" : "↓")}
                    </span>
                  </button>
                </th>
              ))}
            </tr>
          </thead>
          <tbody className="divide-y divide-white/8">
            {shown.map((card) => (
              <tr key={card.card}>
                <th scope="row" className="py-1.5 pr-4 font-normal break-words">{card.card}</th>
                <td className="py-1.5 pr-4">{whole(card.seen)}</td>
                <td className="py-1.5 pr-4">{whole(card.played)}</td>
                <td className="py-1.5 pr-4">{card.average_turn_played === null ? "–" : one(card.average_turn_played)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      {shown.length < sorted.length && (
        <MoreButton onClick={() => setShowsAll(true)}>{t("bots.results.showAllCards", { count: sorted.length })}</MoreButton>
      )}
    </ResultSection>
  );
}
