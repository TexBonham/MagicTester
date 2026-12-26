import { useTranslation } from "react-i18next";

import { useNumberFormats } from "../../hooks/useNumberFormats";
import type { Estimate, RunComparison, RunResults } from "../../services/botRuns";
import { ResultTile } from "./ResultParts";
import { RunFactsLine } from "./RunFacts";
import { RunLineSample } from "./RunLine";
import { addsEvents, namesItsEvents } from "./runNames";

type TwoRuns = readonly [RunResults, RunResults];

/** Which line is which run, each named by what differs. */
export function RunKey({ runs, names }: { runs: TwoRuns; names: readonly [string, string] }) {
  const { t } = useTranslation("game");
  return (
    <ul aria-label={t("bots.results.twoRuns")} className="flex flex-col gap-2">
      {runs.map(({ header }, index) => (
        <li key={header.id} className="flex items-start gap-3">
          <span className="flex h-5 items-center"><RunLineSample index={index} /></span>
          <span className="min-w-0">
            <span className="text-sm font-medium break-words text-slate-100">{names[index]}</span>
            <RunFactsLine run={header} namesEvents={namesItsEvents(header, runs[1 - index].header)} />
          </span>
        </li>
      ))}
    </ul>
  );
}

/** Whether the two runs differ by more than their margin. A single shared game has none to say so. */
function isClear({ value, margin }: Estimate): boolean {
  return value !== 0 && Math.abs(value) >= (margin ?? 0);
}

interface CostTileProps {
  runs: TwoRuns;
  /** What the second run is called. */
  name: string;
  comparison: RunComparison;
}

/** How much later or sooner the second run wins, game by game. */
export function CostTile({ runs: [first, second], name, comparison: { games, turns } }: CostTileProps) {
  const { t } = useTranslation("game");
  const { one } = useNumberFormats();
  const clear = isClear(turns);
  const costs = clear && turns.value > 0 && addsEvents(first.header, second.header);
  const size = one(Math.abs(turns.value));
  const difference = costs ? t("bots.results.cost.turns", { turns: size })
    : t(turns.value > 0 ? "bots.results.cost.later" : "bots.results.cost.sooner", { turns: size });
  const margin = turns.margin === null ? null : one(turns.margin);

  return (
    <ResultTile
      label={t(costs ? "bots.results.cost.what" : "bots.results.cost.average", { run: name })}
      value={clear ? difference : t("bots.results.cost.unclear")}
    >
      {margin === null
        ? games === 1 && <span>{t("bots.results.cost.oneGame")}</span>
        : clear
          ? <span>{t("bots.results.cost.margin", { margin })}</span>
          : turns.value !== 0 && <span>{t("bots.results.cost.withMargin", { difference, margin })}</span>}
      {games < Math.max(first.header.counted, second.header.counted) && (
        <span>{t("bots.results.cost.shared", { count: games })}</span>
      )}
    </ResultTile>
  );
}
