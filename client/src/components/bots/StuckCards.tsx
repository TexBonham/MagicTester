import { useId, useState } from "react";
import { useTranslation } from "react-i18next";

import type { CardSummary, StuckReason } from "../../services/botRuns";
import { MoreButton, ResultSection } from "./ResultParts";

/** So many cards of a group are shown before the player asks for all. */
const FIRST_CARDS = 6;

/** The reasons as the player reads them. */
const GROUPS = [
  { key: "held", reason: "HeldByBot" },
  { key: "spent", reason: "ManaWentElsewhere" },
  { key: "expensive", reason: "TooExpensive" },
  { key: "saved", reason: "SavedByPlan" },
  { key: "nothing", reason: "NothingToAnswer" },
  { key: "noUse", reason: "NotPlayable" },
] as const satisfies readonly { key: string; reason: StuckReason }[];

/** The cards that were in hand to the end, or until it was too full, by what kept them there. Lands have a block of their own. */
export function StuckCards({ cards }: { cards: readonly CardSummary[] }) {
  const { t } = useTranslation("game");
  const groups = GROUPS.map(({ key, reason }) => ({
    key,
    cards: cards
      .filter(({ kind }) => kind !== "Land")
      .map(({ card, seen, stuck }) => ({ card, seen, times: stuck[reason] ?? 0 }))
      .filter(({ times }) => times > 0)
      .sort((one, other) => other.times - one.times || one.seen - other.seen || one.card.localeCompare(other.card)),
  })).filter((group) => group.cards.length > 0);
  const landsStayed = cards.some(({ kind, stuck }) => kind === "Land" && Object.values(stuck).some((times) => times > 0));

  return (
    <ResultSection title={t("bots.results.stuck.title")} note={groups.length > 0 ? t("bots.results.stuck.note") : undefined}>
      {groups.length === 0
        ? <p className="text-sm text-slate-200">{t(landsStayed ? "bots.results.stuck.onlyLands" : "bots.results.stuck.none")}</p>
        : (
          <div className="grid grid-cols-[repeat(auto-fit,minmax(min(100%,11.5rem),1fr))] gap-x-8 gap-y-5">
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
