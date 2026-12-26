import { useId, useState } from "react";
import { useTranslation } from "react-i18next";

import type { CardSummary, StuckReason } from "../../services/botRuns";
import { MoreButton, ResultSection } from "./ResultParts";

/** So many cards of a group are shown before the player asks for all. */
const FIRST_CARDS = 6;

/** The reasons as the player reads them. A card that nothing called for and one that couldn't be played go together:
 *  neither says anything against the card. */
const GROUPS = [
  { key: "held", reasons: ["HeldByBot"] },
  { key: "expensive", reasons: ["TooExpensive"] },
  { key: "nothing", reasons: ["NothingToAnswer", "NotPlayable"] },
] as const satisfies readonly { key: string; reasons: readonly StuckReason[] }[];

/** The cards that were still in hand when a game ended, by what kept them there. */
export function StuckCards({ cards }: { cards: readonly CardSummary[] }) {
  const { t } = useTranslation("game");
  const groups = GROUPS.map(({ key, reasons }) => ({
    key,
    cards: cards
      .map(({ card, seen, stuck }) => ({ card, seen, times: reasons.reduce((sum, reason) => sum + (stuck[reason] ?? 0), 0) }))
      .filter(({ times }) => times > 0)
      .sort((one, other) => other.times - one.times || one.seen - other.seen || one.card.localeCompare(other.card)),
  })).filter((group) => group.cards.length > 0);

  return (
    <ResultSection title={t("bots.results.stuck.title")} note={groups.length > 0 ? t("bots.results.stuck.note") : undefined}>
      {groups.length === 0
        ? <p className="text-sm text-slate-200">{t("bots.results.stuck.none")}</p>
        : (
          <div className="grid grid-cols-1 gap-x-8 gap-y-5 md:grid-cols-3">
            {groups.map((group) => <Group key={group.key} name={group.key} cards={group.cards} />)}
          </div>
        )}
    </ResultSection>
  );
}

interface GroupProps {
  name: (typeof GROUPS)[number]["key"];
  cards: { card: string; seen: number; times: number }[];
}

function Group({ name, cards }: GroupProps) {
  const { t } = useTranslation("game");
  const headingId = useId();
  const [showsAll, setShowsAll] = useState(false);
  const shown = showsAll ? cards : cards.slice(0, FIRST_CARDS);
  return (
    <div className="flex min-w-0 flex-col gap-2">
      <div>
        <h4 id={headingId} className="text-sm font-semibold text-slate-100">{t(`bots.results.stuck.${name}`)}</h4>
        <p className="text-xs leading-5 text-slate-400">{t(`bots.results.stuck.${name}Note`)}</p>
      </div>
      <ul aria-labelledby={headingId} className="flex flex-col divide-y divide-white/8 text-sm text-slate-200">
        {shown.map(({ card, seen, times }) => (
          <li key={card} className="flex items-baseline justify-between gap-3 py-1.5">
            <span className="min-w-0 break-words">{card}</span>
            <span className="shrink-0 text-slate-300 tabular-nums">{t("bots.results.partOf", { part: times, whole: seen })}</span>
          </li>
        ))}
      </ul>
      {shown.length < cards.length && (
        <MoreButton onClick={() => setShowsAll(true)}>{t("bots.results.showAllCards", { count: cards.length })}</MoreButton>
      )}
    </div>
  );
}
