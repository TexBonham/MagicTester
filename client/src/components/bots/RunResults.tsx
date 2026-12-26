import { useState } from "react";
import { useTranslation } from "react-i18next";

import { useNumberFormats } from "../../hooks/useNumberFormats";
import { useRunDate } from "../../hooks/useRunDate";
import { isGoing, type RunComparison, type RunResults as Results } from "../../services/botRuns";
import { CardTable } from "./CardTable";
import { GameList } from "./GameList";
import { HowItWon } from "./HowItWon";
import { LandsAndMana } from "./LandsAndMana";
import { Choice, ResultTile } from "./ResultParts";
import { CostTile, RunKey } from "./RunCompare";
import { RunFactsLine } from "./RunFacts";
import { StuckCards } from "./StuckCards";
import { WinsByTurn } from "./WinsByTurn";
import { RUN_LINES } from "./runLines";
import { runNames } from "./runNames";

/** So many games with a problem are named; the game list has them all. */
const NAMED_PROBLEMS = 10;

interface RunResultsProps {
  /** One run, or two to compare; the second is measured against the first. */
  runs: readonly Results[];
  /** Null with one run, for two without a game in common, and until it is known. */
  comparison: RunComparison | null;
  /** The build of the program that answers now; null while that isn't known. */
  build: string | null;
  /** Told of the heading, which the page may give the focus to. */
  headingRef?: (heading: HTMLHeadingElement | null) => void;
}

/** What a run shows, or two of them beside each other: the program's numbers, put in words and drawn. */
export function RunResults({ runs, comparison, build, headingRef }: RunResultsProps) {
  const { t } = useTranslation("game");
  const dateOf = useRunDate();
  const [first, second] = runs;
  const names = second ? runNames(t, dateOf, first.header, second.header) : null;
  // Of two runs, the one whose details stand below the chart.
  const [chosen, setChosen] = useState<"first" | "second">("first");
  const index = second && chosen === "second" ? 1 : 0;
  const details = runs[index];
  const decks = second && first.header.deck_name !== second.header.deck_name
    ? t("bots.results.twoDecks", { first: first.header.deck_name, second: second.header.deck_name })
    : first.header.deck_name;

  return (
    <div className="flex w-full flex-col gap-4">
      <div className="flex flex-col gap-2">
        <div className="flex flex-wrap items-center gap-3">
          <h2 ref={headingRef} tabIndex={-1} className="text-2xl font-semibold break-words text-white outline-none">{decks}</h2>
          {runs.some(({ header }) => isGoing(header)) && (
            <span className="rounded-full border border-emerald-300/30 bg-emerald-950/60 px-2.5 py-0.5 text-xs font-medium text-emerald-100">
              {t("bots.results.soFar")}
            </span>
          )}
        </div>
        {second && names
          ? <RunKey runs={[first, second]} names={names} />
          : <RunFactsLine run={first.header} />}
        {second && first.header.build !== second.header.build && (
          <p className="text-xs leading-5 text-amber-200">{t("bots.results.otherPrograms")}</p>
        )}
      </div>

      <Problems runs={runs} names={names} />

      {runs.some(({ header }) => header.counted > 0) ? (
        <>
          <Numbers runs={runs} names={names} comparison={comparison} />
          <WinsByTurn runs={runs} names={names ?? []} />
          {names && (
            <div className="flex flex-wrap items-center gap-3">
              <span aria-hidden="true" className="text-sm text-slate-400">{t("bots.results.detailsOf")}</span>
              <Choice
                label={t("bots.results.detailsOf")}
                options={[{ value: "first", text: names[0] }, { value: "second", text: names[1] }]}
                chosen={chosen}
                onChoose={setChosen}
              />
            </div>
          )}
          <HowItWon run={details} color={RUN_LINES[index].color} />
          <StuckCards cards={details.summary.cards} />
          <LandsAndMana turns={details.summary.turns} />
          <CardTable cards={details.summary.cards} />
        </>
      ) : <p className="text-sm text-slate-200">{t("bots.results.nothingYet")}</p>}
      {details.games.length > 0 && <GameList key={details.header.id} run={details.header} games={details.games} build={build} />}
    </div>
  );
}

function Numbers({ runs, names, comparison }: Pick<RunResultsProps, "runs" | "comparison"> & { names: [string, string] | null }) {
  const { t } = useTranslation("game");
  const { one } = useNumberFormats();
  const [first, second] = runs;
  const { header, summary } = first;
  const other = second && names ? { ...second, name: names[1] } : null;
  const partOf = (part: number, { header: { counted } }: Results) => t("bots.results.partOf", { part, whole: counted });
  const { average_win: average } = summary;

  return (
    <div className={`grid grid-cols-2 gap-3 ${other && comparison ? "lg:grid-cols-4" : "sm:grid-cols-3"}`}>
      <ResultTile
        label={t("bots.results.typicalWin.label")}
        value={header.typical_win !== null ? t("bots.results.typicalWin.turn", { turn: header.typical_win })
          : header.counted > 0 ? t("bots.results.noWin", { turn: header.turn_limit }) : "–"}
      >
        {other ? other.header.counted > 0 && (
          <span>
            {other.header.typical_win === null
              ? t("bots.results.typicalWin.otherNone", { run: other.name, turn: other.header.turn_limit })
              : t("bots.results.typicalWin.other", { run: other.name, turn: other.header.typical_win })}
          </span>
        ) : average && summary.won > 0 && (
          <span>
            {average.margin === null
              ? t("bots.results.typicalWin.average", { turn: one(average.value) })
              : t("bots.results.typicalWin.averageWithMargin", { turn: one(average.value), margin: one(average.margin) })}
          </span>
        )}
      </ResultTile>
      {second && other && comparison && <CostTile runs={[first, second]} name={other.name} comparison={comparison} />}
      <ResultTile label={t("bots.results.wonBy", { turn: header.turn_limit })} value={partOf(summary.won, first)}>
        {other
          ? <span>{t("bots.results.other", { run: other.name, value: partOf(other.summary.won, other) })}</span>
          : summary.earliest_win !== null && <span>{t("bots.results.earliest", { turn: summary.earliest_win })}</span>}
      </ResultTile>
      <ResultTile label={t("bots.results.ownCards")} value={partOf(summary.lost_to_own_cards, first)}>
        {other && <span>{t("bots.results.other", { run: other.name, value: partOf(other.summary.lost_to_own_cards, other) })}</span>}
      </ResultTile>
    </div>
  );
}

/** The games that crashed or stalled. They say nothing about the deck, but perhaps something about a card. */
function Problems({ runs, names }: Pick<RunResultsProps, "runs"> & { names: [string, string] | null }) {
  const { t } = useTranslation("game");
  const problems = runs.map(({ header, summary: { stalled, crashed } }, index) => ({
    id: header.id,
    name: names?.[index],
    numbers: [...stalled, ...crashed].sort((one, other) => one - other),
  })).filter(({ numbers }) => numbers.length > 0);
  if (problems.length === 0) return null;
  return (
    <div className="flex flex-col rounded-lg border border-amber-500/30 bg-amber-500/10 px-3 py-2 text-xs leading-5 text-amber-200">
      {problems.map(({ id, name, numbers }) => (
        <p key={id}>
          {name && `${name}: `}
          {t("bots.results.problems", {
            count: numbers.length,
            numbers: numbers.slice(0, NAMED_PROBLEMS).join(", ") + (numbers.length > NAMED_PROBLEMS ? " …" : ""),
          })}
        </p>
      ))}
      <p>{t("bots.results.reportCard")}</p>
    </div>
  );
}
