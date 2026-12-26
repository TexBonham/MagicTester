import { useId, type ReactNode } from "react";
import { useTranslation } from "react-i18next";

import { BOT_EVENTS_KEY } from "../../constants/storage";
import type { BotLab, RunRefusal } from "../../services/botRuns";
import type { SoloEvent } from "../../services/soloEvents";
import type { SoloOpponentCount } from "../../services/soloPractice";
import { UnknownCards } from "../solo/SoloCardCheck";
import { SoloPracticePanel, type SoloPracticePanelProps } from "../solo/SoloPracticePanel";

/** Why a run did not start. */
export type StartFailure =
  | RunRefusal
  /** The deck list couldn't be put together, for this reason. */
  | { type: "NoDeckList"; reason: string }
  | { type: "Unexplained" };

/** What the page keeps of the settings while it shows something else. The events have a list of their own. */
export interface KeptSettings {
  /** The number of games as the player typed it, which may be none that is allowed. */
  games: string;
  opponents: SoloOpponentCount;
}

export interface RunChoices {
  games: number;
  opponents: SoloOpponentCount;
  events: SoloEvent[];
}

/** The number in the box, or null when no run can have it. */
function readGames(text: string, lab: BotLab | null): number | null {
  const games = text.trim() === "" ? NaN : Number(text);
  return Number.isInteger(games) && games >= 1 && games <= (lab?.max_games ?? Infinity) ? games : null;
}

interface RunSetupProps extends Pick<SoloPracticePanelProps, "deckName" | "deckProblem" | "cardCheck" | "startingLife" | "onEditDeck"> {
  /** Null until the program has said what it can do. */
  lab: BotLab | null;
  /** Whether a run can be started, and if not, whether that is because of the one that goes on. */
  status: "ready" | "waiting" | "starting" | "runGoesOn";
  failure: StartFailure | null;
  settings: KeptSettings;
  /** Told of every change, also of the events, with what the page keeps. */
  onChange: (settings: KeptSettings) => void;
  onRun: (choices: RunChoices) => void;
}

/** The settings of a run: Solo Practice's panel, with the number of games. */
export function RunSetup({
  deckName, deckProblem, cardCheck, startingLife, lab, status, failure, settings, onChange, onEditDeck, onRun,
}: RunSetupProps) {
  const { t } = useTranslation("game");
  const rangeId = useId();
  const games = readGames(settings.games, lab);

  const describe = (problem: StartFailure): ReactNode => {
    switch (problem.type) {
      case "UnknownCards":
        return <UnknownCards names={problem.cards} deckName={deckName ?? ""} onEditDeck={onEditDeck} />;
      case "UnplayableEvents":
        return t("bots.refused.unplayableEvents", { count: problem.cards.length, cards: problem.cards.join(", ") });
      case "NotACommanderDeck":
        return t("bots.refused.notACommanderDeck", { reason: problem.reason });
      case "Games":
        return t("bots.refused.games", { max: lab?.max_games });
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
        loading={status !== "ready" || games === null}
        onEditDeck={onEditDeck}
        onStart={(opponents, events) => games !== null && onRun({ games, opponents, events })}
        startLabels={{
          start: status === "starting" ? t("bots.setup.starting") : t("bots.setup.run"),
          startAnyway: t("bots.setup.runAnyway"),
        }}
        eventsKey={BOT_EVENTS_KEY}
        startOpponents={settings.opponents}
        onSettingsChange={(opponents) => onChange({ ...settings, opponents })}
      >
        <div className="flex flex-col gap-1">
          <label className="flex flex-col gap-1 text-xs text-slate-400">
            {t("bots.setup.games")}
            {/* The number stays as it was typed: a run with another one would start something the player didn't ask for. */}
            <input
              type="number"
              min={1}
              max={lab?.max_games}
              value={settings.games}
              aria-invalid={games === null}
              aria-describedby={rangeId}
              onChange={(event) => onChange({ ...settings, games: event.currentTarget.value })}
              className={`w-full rounded-[10px] border bg-gray-800/60 px-3 py-2 text-sm text-white ${games === null ? "border-amber-500/70" : "border-gray-700"}`}
            />
          </label>
          {lab && (
            <p className="mt-1 text-xs leading-5 text-slate-400">
              <span id={rangeId} className={games === null ? "text-amber-200" : undefined}>
                {games === null
                  ? t("bots.refused.games", { max: lab.max_games })
                  : t("bots.setup.gamesRange", { max: lab.max_games })}
              </span>
              {" "}{t("bots.setup.turnLimit", { turn: lab.turn_limit })}
            </p>
          )}
        </div>
      </SoloPracticePanel>
      {status === "runGoesOn" && (
        <p className="mt-3 text-xs leading-5 text-slate-400">{t("bots.setup.oneAtATime")}</p>
      )}
    </>
  );
}
