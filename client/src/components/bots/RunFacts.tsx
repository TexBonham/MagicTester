import { useTranslation } from "react-i18next";

import { useRunDate } from "../../hooks/useRunDate";
import type { RunHeader } from "../../services/botRuns";
import { eventText } from "../solo/eventText";

function useGamesPlayed(): (run: RunHeader) => string {
  const { t } = useTranslation("game");
  return ({ state, games, finished }) => {
    switch (state) {
      case "Done":
        return t("bots.facts.games", { count: games });
      case "Stopped":
        return t("bots.facts.gamesStopped", { finished, games });
      case "Running":
        return t("bots.facts.gamesSoFar", { finished, games });
      case "LoadingCards":
        return t("bots.progress.loadingCards");
    }
  };
}

/** When a run was played, how many games and opponents it had, which events, unless its name tells them, and what plan. */
export function RunFactsLine({ run, namesEvents = false }: { run: RunHeader; namesEvents?: boolean }) {
  const { t } = useTranslation("game");
  const dateOf = useRunDate();
  const gamesPlayed = useGamesPlayed();

  return (
    <span className="flex flex-col text-xs leading-5 text-slate-400">
      <span className="flex flex-wrap gap-x-3">
        <span>{dateOf(run)}</span>
        <span>{gamesPlayed(run)}</span>
        <span>{t("bots.facts.opponents", { count: run.opponents })}</span>
      </span>
      {run.events.length > 0 && !namesEvents && (
        <span className="flex flex-wrap gap-x-3">
          {/* By position: the list never changes, and two events can be the same. */}
          {run.events.map((event, index) => (
            <span key={index}>{eventText(t, event)}</span>
          ))}
        </span>
      )}
      {run.plan_rules ? <span>{t("bots.facts.plan", { count: run.plan_rules })}</span> : null}
    </span>
  );
}

/** A run in the list: what was played, and its typical win. */
export function RunFacts({ run }: { run: RunHeader }) {
  const { t } = useTranslation("game");

  return (
    <div className="min-w-0 flex-1 basis-56">
      <h3 className="text-base font-semibold break-words text-white">{run.deck_name}</h3>
      <RunFactsLine run={run} />
      {run.counted > 0 && (
        <p className="mt-1 text-sm text-slate-200">
          {run.typical_win === null
            ? t("bots.facts.noTypicalWin", { turn: run.turn_limit })
            : t("bots.facts.typicalWin", { turn: run.typical_win })}
        </p>
      )}
    </div>
  );
}
