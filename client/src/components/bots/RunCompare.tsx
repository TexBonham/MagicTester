import { useState } from "react";
import { useTranslation } from "react-i18next";

import { useNumberFormats } from "../../hooks/useNumberFormats";
import { onlyEventsChanged, onlyPlanAdded, type RunChange, type RunComparison, type RunResults } from "../../services/botRuns";
import { MoreButton, ResultTile } from "./ResultParts";
import { RunFactsLine } from "./RunFacts";
import { RunLineSample } from "./RunLine";
import { addedEventNames, namesItsEvents } from "./runNames";

type TwoRuns = readonly [RunResults, RunResults];

/** So many changed cards are named in each direction before the player asks for all. */
const FIRST_CARDS = 4;

interface RunKeyProps {
  runs: TwoRuns;
  names: readonly [string, string];
  /** Null for two runs that share no game. */
  change: RunChange | null;
}

/** Which line is which run, each named by what differs, and what was changed in the deck for the second. */
export function RunKey({ runs, names, change }: RunKeyProps) {
  const { t } = useTranslation("game");
  return (
    <ul aria-label={t("bots.results.twoRuns")} className="flex flex-col gap-2">
      {runs.map(({ header }, index) => (
        <li key={header.id} className="flex items-start gap-3">
          <span className="flex h-5 items-center"><RunLineSample index={index} /></span>
          <span className="min-w-0">
            <span className="text-sm font-medium break-words text-slate-100">{names[index]}</span>
            <RunFactsLine run={header} namesEvents={namesItsEvents(header, runs[1 - index].header)} />
            {index === 1 && change && (
              // Of a run without a plan and one with it, the names say as much.
              <ChangedDeck change={change} plans={runs.every((run) => run.header.plan_rules)} />
            )}
          </span>
        </li>
      ))}
    </ul>
  );
}

/** Each card once, with the number of its copies where there are more: "2 Mountain". */
function withCounts(cards: readonly string[]): string[] {
  const counts = new Map<string, number>();
  for (const card of cards) counts.set(card, (counts.get(card) ?? 0) + 1);
  return [...counts].map(([card, count]) => (count > 1 ? `${count} ${card}` : card));
}

/** `plans`: both runs have a game plan. */
function ChangedDeck({ change, plans }: { change: RunChange; plans: boolean }) {
  const { t } = useTranslation("game");
  const [showsAll, setShowsAll] = useState(false);
  const [cardsIn, cardsOut] = [withCounts(change.cards_in), withCounts(change.cards_out)];
  const list = (cards: string[]) => {
    const more = cards.length - FIRST_CARDS;
    return showsAll || more <= 0 ? cards.join(", ")
      : t("bots.results.changed.andMore", { cards: cards.slice(0, FIRST_CARDS).join(", "), count: more });
  };
  return (
    <span className="flex flex-col text-xs leading-5 break-words text-slate-300">
      {plans && change.plan === "Different" && <span>{t("bots.results.changed.plan")}</span>}
      {change.commanders === "Different" && <span>{t("bots.results.changed.commander")}</span>}
      {cardsIn.length > 0 && <span>{t("bots.results.changed.in", { cards: list(cardsIn) })}</span>}
      {cardsOut.length > 0 && <span>{t("bots.results.changed.out", { cards: list(cardsOut) })}</span>}
      {!showsAll && Math.max(cardsIn.length, cardsOut.length) > FIRST_CARDS && (
        <span className="mt-1">
          <MoreButton onClick={() => setShowsAll(true)}>{t("bots.results.changed.showAll")}</MoreButton>
        </span>
      )}
    </span>
  );
}

interface CostTileProps {
  runs: TwoRuns;
  names: readonly [string, string];
  comparison: RunComparison;
}

/**
 * How much later or sooner the second run wins, game by game. That is what its events cost, or what its game plan
 * brings, if nothing else changed, not even the program.
 */
export function CostTile({ runs: [first, second], names, comparison }: CostTileProps) {
  const { t } = useTranslation("game");
  const { oneOrLess } = useNumberFormats();
  const { games, turns: { value, margin }, turns_difference: difference } = comparison;
  const clear = difference === "Clear";
  const cost = onlyEventsChanged(comparison, "Added", first.header, second.header) && !(clear && value < 0);
  const gain = onlyPlanAdded(comparison, first.header, second.header) && !(clear && value > 0);
  // The form of the word goes by the number itself.
  const size = { turns: oneOrLess(Math.abs(value)), count: Math.abs(value) };
  const inWords = t(value > 0 ? "bots.results.cost.later" : "bots.results.cost.sooner", size);

  return (
    <ResultTile
      label={cost
        ? t("bots.results.cost.what", { events: addedEventNames(t, first.header, second.header) })
        : t(gain ? "bots.results.cost.plan" : "bots.results.cost.difference")}
      value={!clear ? t("bots.results.cost.unclear") : cost ? t("bots.results.cost.turns", size) : inWords}
    >
      {!cost && !gain && <span>{t("bots.results.cost.between", { first: names[0], second: names[1] })}</span>}
      {margin === null
        ? games === 1 && <span>{t("bots.results.cost.oneGame")}</span>
        : clear
          ? <span>{t("bots.results.cost.margin", { margin: oneOrLess(margin) })}</span>
          : value !== 0 && <span>{t("bots.results.cost.withMargin", { difference: inWords, margin: oneOrLess(margin) })}</span>}
      {games < Math.max(first.header.counted, second.header.counted) && (
        <span>{t("bots.results.cost.shared", { count: games })}</span>
      )}
      <span>{t("bots.results.cost.withoutWin", { turn: first.header.turn_limit + 1 })}</span>
    </ResultTile>
  );
}
