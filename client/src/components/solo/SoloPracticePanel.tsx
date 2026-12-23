import { useState } from "react";
import { useTranslation } from "react-i18next";

import { SOLO_OPPONENT_COUNTS, type SoloOpponentCount } from "../../services/soloPractice";
import { menuButtonClass } from "../menu/buttonStyles";

interface SoloPracticePanelProps {
  /** The chosen deck's display name, or null when none is chosen. */
  deckName: string | null;
  /** Why the chosen deck cannot be played, ready to show; null when it can. */
  deckProblem: string | null;
  /** Each player's starting life in the format. */
  startingLife: number;
  /** True while card data loads. */
  loading: boolean;
  onStart: (opponents: SoloOpponentCount) => void;
}

/** Solo practice's side of the setup page: the chosen deck, how many do-nothing opponents, and Start. */
export function SoloPracticePanel({
  deckName,
  deckProblem,
  startingLife,
  loading,
  onStart,
}: SoloPracticePanelProps) {
  const { t } = useTranslation("game");
  const [opponents, setOpponents] = useState<SoloOpponentCount>(1);
  const cannotStart = deckName === null || deckProblem !== null || loading;

  return (
    <div className="flex flex-col gap-4">
      <div>
        <span className="text-xs text-slate-400">{t("solo.yourDeck")}</span>
        {deckName === null ? (
          <p className="mt-1 text-sm text-slate-500">{t("gameSetup.selectDeckPrompt")}</p>
        ) : (
          <h3 className="mt-1 truncate text-base font-semibold text-white" title={deckName}>
            {deckName}
          </h3>
        )}
        {deckProblem && (
          <div
            role="alert"
            className="mt-3 rounded-lg border border-amber-500/30 bg-amber-500/10 px-3 py-2 text-xs text-amber-200"
          >
            {deckProblem}
          </div>
        )}
      </div>

      <div className="flex flex-col gap-1">
        <span className="text-xs text-slate-400">{t("solo.opponents")}</span>
        <div
          role="radiogroup"
          aria-label={t("solo.opponents")}
          className="grid grid-cols-3 gap-1 rounded-[10px] border border-gray-700 bg-gray-950/70 p-1"
        >
          {SOLO_OPPONENT_COUNTS.map((count) => (
            <button
              key={count}
              type="button"
              role="radio"
              aria-checked={opponents === count}
              onClick={() => setOpponents(count)}
              className={`rounded-[7px] px-3 py-1.5 text-xs font-medium transition-colors ${
                opponents === count
                  ? "bg-indigo-600 text-white"
                  : "bg-gray-800 text-gray-400 hover:bg-gray-700 hover:text-gray-200"
              }`}
            >
              {count}
            </button>
          ))}
        </div>
        <p className="mt-1 text-xs leading-5 text-slate-400">
          {t("solo.opponentsNote", { life: startingLife })}
        </p>
      </div>

      <button
        type="button"
        onClick={() => onStart(opponents)}
        disabled={cannotStart}
        className={menuButtonClass({
          tone: "emerald",
          size: "lg",
          disabled: cannotStart,
          className: "w-full px-6 text-center",
        })}
      >
        {t("solo.start")}
      </button>
    </div>
  );
}
