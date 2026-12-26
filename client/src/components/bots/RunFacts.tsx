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
    }
  };
}

interface RunFactsProps {
  run: RunHeader;
  /** A win counts up to this turn; null until the program has said which it is. */
  turnLimit: number | null;
}

/** What was played in a run, and its typical win: the head of its results and its entry in the list. */
export function RunFacts({ run, turnLimit }: RunFactsProps) {
  const { t } = useTranslation("game");
  const dateOf = useRunDate();
  const gamesPlayed = useGamesPlayed();

  return (
    <div className="min-w-0 flex-1 basis-56">
      <h3 className="text-base font-semibold break-words text-white">{run.deck_name}</h3>
      <p className="mt-0.5 flex flex-wrap gap-x-3 text-xs leading-5 text-slate-400">
        <span>{dateOf(run)}</span>
        <span>{gamesPlayed(run)}</span>
        <span>{t("bots.facts.opponents", { count: run.opponents })}</span>
      </p>
      {run.events.length > 0 && (
        <p className="flex flex-wrap gap-x-3 text-xs leading-5 text-slate-400">
          {/* By position: the list never changes, and two events can be the same. */}
          {run.events.map((event, index) => (
            <span key={index}>{eventText(t, event)}</span>
          ))}
        </p>
      )}
      {run.finished > 0 && <TypicalWin turn={run.typical_win} turnLimit={turnLimit} />}
    </div>
  );
}

function TypicalWin({ turn, turnLimit }: { turn: number | null; turnLimit: number | null }) {
  const { t } = useTranslation("game");
  if (turn === null && turnLimit === null) return null;
  return (
    <p className="mt-1 text-sm text-slate-200">
      {turn === null
        ? t("bots.facts.noTypicalWin", { turn: turnLimit })
        : t("bots.facts.typicalWin", { turn })}
    </p>
  );
}
