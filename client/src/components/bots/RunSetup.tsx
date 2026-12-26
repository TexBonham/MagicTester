import { useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";

import { BOT_EVENTS_KEY } from "../../constants/storage";
import { DEFAULT_GAMES, MAX_GAMES, type RunRefusal } from "../../services/botRuns";
import type { SoloEvent } from "../../services/soloEvents";
import type { SoloOpponentCount } from "../../services/soloPractice";
import { UnknownCards } from "../solo/SoloCardCheck";
import { SoloPracticePanel, type SoloPracticePanelProps } from "../solo/SoloPracticePanel";
import { IntegerField } from "../ui/IntegerField";

/** Why a run did not start. */
export type StartFailure =
  | RunRefusal
  /** The deck list couldn't be put together, for this reason. */
  | { type: "NoDeckList"; reason: string }
  | { type: "Unexplained" };

export interface RunChoices {
  games: number;
  opponents: SoloOpponentCount;
  events: SoloEvent[];
}

interface RunSetupProps extends Pick<SoloPracticePanelProps, "deckName" | "deckProblem" | "cardCheck" | "startingLife" | "onEditDeck"> {
  /** A win counts up to this turn; null until the program has said which it is. */
  turnLimit: number | null;
  /** Whether a run can be started, and if not, whether that is because of the one that goes on. */
  status: "ready" | "waiting" | "starting" | "runGoesOn";
  failure: StartFailure | null;
  onRun: (choices: RunChoices) => void;
}

/** The settings of a run: Solo Practice's panel, with the number of games. */
export function RunSetup({
  deckName, deckProblem, cardCheck, startingLife, turnLimit, status, failure, onEditDeck, onRun,
}: RunSetupProps) {
  const { t } = useTranslation("game");
  const [games, setGames] = useState(DEFAULT_GAMES);

  const describe = (problem: StartFailure): ReactNode => {
    switch (problem.type) {
      case "UnknownCards":
        return <UnknownCards names={problem.cards} deckName={deckName ?? ""} onEditDeck={onEditDeck} />;
      case "UnplayableEvents":
        return t("bots.refused.unplayableEvents", { count: problem.cards.length, cards: problem.cards.join(", ") });
      case "NotACommanderDeck":
        return t("bots.refused.notACommanderDeck", { reason: problem.reason });
      case "Games":
        return t("bots.refused.games", { max: MAX_GAMES });
      case "Opponents":
        return t("bots.refused.opponents");
      case "AnotherRunIsGoingOn":
        return t("bots.refused.anotherRun");
      case "NoCardData":
        return t("bots.refused.noCardData");
      case "NoDeckList":
        return problem.reason;
      case "Unexplained":
        return t("bots.refused.unexplained");
    }
  };

  return (
    <>
      <SoloPracticePanel
        deckName={deckName}
        deckProblem={deckProblem}
        cardCheck={cardCheck}
        setupError={failure && describe(failure)}
        startingLife={startingLife}
        loading={status !== "ready"}
        onEditDeck={onEditDeck}
        onStart={(opponents, events) => onRun({ games, opponents, events })}
        startLabels={{
          start: status === "starting" ? t("bots.setup.starting") : t("bots.setup.run"),
          startAnyway: t("bots.setup.runAnyway"),
        }}
        eventsKey={BOT_EVENTS_KEY}
      >
        <div className="flex flex-col gap-1">
          <label className="flex flex-col gap-1 text-xs text-slate-400">
            {t("bots.setup.games")}
            <IntegerField
              value={games}
              min={1}
              max={MAX_GAMES}
              onCommit={setGames}
              className="w-full rounded-[10px] border border-gray-700 bg-gray-800/60 px-3 py-2 text-sm text-white"
            />
          </label>
          <p className="mt-1 text-xs leading-5 text-slate-400">
            {t("bots.setup.gamesRange", { max: MAX_GAMES })}
            {turnLimit !== null && ` ${t("bots.setup.turnLimit", { turn: turnLimit })}`}
          </p>
        </div>
      </SoloPracticePanel>
      {status === "runGoesOn" && (
        <p className="mt-3 text-xs leading-5 text-slate-400">{t("bots.setup.oneAtATime")}</p>
      )}
    </>
  );
}
