import { useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";

import type { SoloCardCheckState } from "../../hooks/useSoloCardCheck";
import { useSoloEventChecks, type SoloEventCheck } from "../../hooks/useSoloEventChecks";
import { loadSoloEvents, saveSoloEvents, type SoloEvent, type SoloEventsKey } from "../../services/soloEvents";
import { SOLO_OPPONENT_COUNTS, type SoloOpponentCount } from "../../services/soloPractice";
import { menuButtonClass } from "../menu/buttonStyles";
import { SoloCardCheck, SoloNotice } from "./SoloCardCheck";
import { SoloEvents } from "./SoloEvents";

/** What an event's card means for Start: nothing, "Play anyway", a wait, or no start. */
const EVENT_CARD_START: Record<SoloEventCheck, "ready" | "warned" | "checking" | "blocked"> = {
  Ready: "ready",
  MayPlayWrongly: "warned",
  Failed: "warned",
  Checking: "checking",
  Empty: "blocked",
  Unknown: "blocked",
  CannotBeCast: "blocked",
  OnlyAnswersSpells: "blocked",
  CannotAnswerSpells: "blocked",
};

export interface SoloPracticePanelProps {
  /** The chosen deck's display name, or null when none is chosen. */
  deckName: string | null;
  /** Why the chosen deck cannot be played, ready to show; null when it can. */
  deckProblem: string | null;
  /** What is known about whether the deck's cards work; null when no deck is chosen. */
  cardCheck: SoloCardCheckState | null;
  /** Why the last solo game did not start, ready to show; null when none failed. */
  setupError: ReactNode;
  /** Each player's starting life in the format. */
  startingLife: number;
  /** True while card data loads. */
  loading: boolean;
  onEditDeck: () => void;
  onStart: (opponents: SoloOpponentCount, events: SoloEvent[]) => void;
  /** What the button says for a deck in order, and for one whose cards may play wrongly. */
  startLabels?: { start: string; startAnyway: string };
  /** Which page's events these are; Solo Practice's by default. */
  eventsKey?: SoloEventsKey;
  /** The opponents to begin with, where the page keeps them. */
  startOpponents?: SoloOpponentCount;
  /** Told of every change of the opponents or the events. */
  onSettingsChange?: (opponents: SoloOpponentCount) => void;
  /** Further settings, between the deck and the opponents. */
  children?: ReactNode;
  /** Further settings under the events. */
  afterEvents?: ReactNode;
}

/**
 * Solo practice's side of the setup page: the chosen deck, how many do-nothing opponents, what they will
 * cast and when, which cards may not work, and Start. A deck that cannot be read blocks the start, and so
 * does an unknown card, as the engine would refuse the deck; an unsupported card only warns. The same goes
 * for the card of an event. Bot Testing sets up its games with the same panel (`RunSetup`).
 */
export function SoloPracticePanel({
  deckName,
  deckProblem,
  cardCheck,
  setupError,
  startingLife,
  loading,
  onEditDeck,
  onStart,
  startLabels,
  eventsKey,
  startOpponents = 1,
  onSettingsChange,
  children,
  afterEvents,
}: SoloPracticePanelProps) {
  const { t } = useTranslation("game");
  const [opponents, setOpponents] = useState(startOpponents);
  const [events, setEvents] = useState(() => loadSoloEvents(eventsKey));
  const eventChecks = useSoloEventChecks(events);
  const eventCards = eventChecks.map((check) => EVENT_CARD_START[check]);
  const changeEvents = (changed: SoloEvent[]) => {
    setEvents(changed);
    saveSoloEvents(changed, eventsKey);
    onSettingsChange?.(opponents);
  };
  const changeOpponents = (count: SoloOpponentCount) => {
    setOpponents(count);
    onSettingsChange?.(count);
  };
  const checking = cardCheck?.status === "checking" || eventCards.includes("checking");
  const unreadable = cardCheck?.status === "unreadable";
  const hasUnknownCards = cardCheck?.status === "checked" && cardCheck.unknownCards.length > 0;
  const mayPlayWrongly =
    cardCheck?.status === "failed"
    || (cardCheck?.status === "checked" && cardCheck.unsupportedCards.length > 0)
    || eventCards.includes("warned");
  const cannotStart =
    deckName === null || deckProblem !== null || unreadable || hasUnknownCards
    || eventCards.includes("blocked") || checking || loading;
  const startLabel = checking
    ? t("solo.checkingCards")
    : mayPlayWrongly && !cannotStart
      ? startLabels?.startAnyway ?? t("solo.playAnyway")
      : startLabels?.start ?? t("solo.start");

  return (
    <div className="flex flex-col gap-4">
      {setupError && <SoloNotice>{setupError}</SoloNotice>}

      <div>
        <span className="text-xs text-slate-400">{t("solo.yourDeck")}</span>
        {deckName === null ? (
          <p className="mt-1 text-sm text-slate-500">{t("gameSetup.selectDeckPrompt")}</p>
        ) : (
          <h3 className="mt-1 truncate text-base font-semibold text-white" title={deckName}>
            {deckName}
          </h3>
        )}
        {/* The engine's first reason against a deck with unknown cards is those cards, named below. */}
        {deckProblem && !hasUnknownCards && (
          <div className="mt-3">
            <SoloNotice>{deckProblem}</SoloNotice>
          </div>
        )}
      </div>

      {children}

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
              onClick={() => changeOpponents(count)}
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

      <SoloEvents events={events} checks={eventChecks} onChange={changeEvents} />

      {afterEvents}

      {deckName !== null && cardCheck && (
        <SoloCardCheck check={cardCheck} deckName={deckName} onEditDeck={onEditDeck} />
      )}

      <button
        type="button"
        onClick={() => onStart(opponents, events)}
        disabled={cannotStart}
        className={menuButtonClass({
          tone: "emerald",
          size: "lg",
          disabled: cannotStart,
          className: "w-full px-6 text-center",
        })}
      >
        {startLabel}
      </button>
    </div>
  );
}
