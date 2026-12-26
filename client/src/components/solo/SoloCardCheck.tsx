import { useId, type ReactNode } from "react";
import { useTranslation } from "react-i18next";

import type { SoloCardCheckState } from "../../hooks/useSoloCardCheck";
import { describeUnsupportedGaps, type UnsupportedCard } from "../../services/deckCompatibility";
import { menuButtonClass } from "../menu/buttonStyles";

interface SoloCardCheckProps {
  check: SoloCardCheckState;
  deckName: string;
  onEditDeck: () => void;
}

/** Which of the deck's cards are missing or may play wrongly. Card names and lines are the engine's text, shown as sent. */
export function SoloCardCheck({ check, deckName, onEditDeck }: SoloCardCheckProps) {
  const { t } = useTranslation(["game", "multiplayer"]);

  switch (check.status) {
    case "checking":
      return null;
    case "random":
      return <p className="text-xs leading-5 text-slate-400">{t("solo.cardCheck.random")}</p>;
    case "unreadable":
      return <SoloNotice>{t("multiplayer:page.couldNotLoadDeck")}</SoloNotice>;
    case "failed":
      return <SoloNotice>{t("solo.cardCheck.failed")}</SoloNotice>;
    case "checked":
      return (
        <>
          {check.unknownCards.length > 0 && (
            <SoloNotice>
              <UnknownCards names={check.unknownCards} deckName={deckName} onEditDeck={onEditDeck} />
            </SoloNotice>
          )}
          {check.unsupportedCards.length > 0 && <UnsupportedCards cards={check.unsupportedCards} />}
        </>
      );
  }
}

interface UnknownCardsProps {
  names: readonly string[];
  deckName: string;
  onEditDeck: () => void;
}

/** The names that no card has, and the way to the deck to correct them. */
export function UnknownCards({ names, deckName, onEditDeck }: UnknownCardsProps) {
  const { t } = useTranslation("game");

  return (
    <>
      <p>{t("solo.cardCheck.unknown", { count: names.length })}</p>
      <ul className="mt-2 flex max-h-40 flex-col gap-1 overflow-y-auto font-semibold break-words" tabIndex={0}>
        {names.map((name) => (
          <li key={name}>{name}</li>
        ))}
      </ul>
      {/* The deck list drops an imported deck with an unknown card, and its edit button with it. */}
      <button
        type="button"
        onClick={onEditDeck}
        className={menuButtonClass({ tone: "amber", size: "xs", className: "mt-3 w-full text-center" })}
      >
        {t("gameSetup.deckPreview.editDeck", { name: deckName })}
      </button>
    </>
  );
}

function UnsupportedCards({ cards }: { cards: UnsupportedCard[] }) {
  const { t } = useTranslation("game");
  const headingId = useId();

  return (
    <div>
      <h4 id={headingId} className="text-xs font-semibold text-amber-200">
        {t("solo.cardCheck.unsupported", { count: cards.length })}
      </h4>
      <ul
        aria-labelledby={headingId}
        tabIndex={0}
        className="mt-2 flex max-h-64 flex-col gap-2 overflow-y-auto rounded-lg border border-white/10 bg-black/18 px-3 py-2 break-words"
      >
        {cards.map((card) => (
          <li key={card.name}>
            <p className="text-sm font-medium text-white">{card.name}</p>
            <UnsupportedLines card={card} />
          </li>
        ))}
      </ul>
    </div>
  );
}

/** The printed lines that may be wrong, each once; the engine's own labels when it sent no line. */
function UnsupportedLines({ card }: { card: UnsupportedCard }) {
  const lines = new Set(card.gap_details?.flatMap(({ source_text }) => source_text || []));
  const className = "text-xs leading-5 text-slate-400";
  if (lines.size === 0) return <p className={className}>{describeUnsupportedGaps(card)}</p>;
  return [...lines].map((line) => (
    <p key={line} className={className}>
      <q>{line}</q>
    </p>
  ));
}

/** An amber note about something that affects the start. */
export function SoloNotice({ children }: { children: ReactNode }) {
  return (
    <div
      role="alert"
      className="rounded-lg border border-amber-500/30 bg-amber-500/10 px-3 py-2 text-xs text-amber-200"
    >
      {children}
    </div>
  );
}
