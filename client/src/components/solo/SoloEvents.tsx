import { useId } from "react";
import { useTranslation } from "react-i18next";

import type { SoloEventCheck } from "../../hooks/useSoloEventChecks";
import {
  LAST_EVENT_TURN,
  MAX_SOLO_EVENTS,
  SOLO_EVENT_CARDS,
  SOLO_EVENT_KINDS,
  firstEventTurn,
  type SoloEvent,
  type SoloEventKind,
} from "../../services/soloEvents";
import { CardNameAutocomplete } from "../chrome/debugFields";
import { menuButtonClass } from "../menu/buttonStyles";
import { IntegerField } from "../ui/IntegerField";
import { MenuSelect } from "../ui/MenuSelect";

const NEW_EVENT: SoloEvent = { kind: "boardWipe", afterTurn: 5, card: SOLO_EVENT_CARDS.boardWipe };

/** What the player is told about an event's card; nothing while it is in order or not checked yet. */
const CHECK_MESSAGES = {
  Ready: null,
  Checking: null,
  Empty: "solo.events.check.empty",
  Unknown: "solo.events.check.unknown",
  CannotBeCast: "solo.events.check.cannotBeCast",
  OnlyAnswersSpells: "solo.events.check.onlyAnswersSpells",
  CannotAnswerSpells: "solo.events.check.cannotAnswerSpells",
  MayPlayWrongly: "solo.events.check.mayPlayWrongly",
  Failed: "solo.events.check.failed",
} as const satisfies Record<SoloEventCheck, string | null>;

const FIELD_CLASS = "rounded-lg border border-gray-700 bg-gray-800/60 px-2 py-1 text-sm text-white";

interface SoloEventsProps {
  events: readonly SoloEvent[];
  /** What is known about each event's card, in the order of `events`. */
  checks: readonly SoloEventCheck[];
  onChange: (events: SoloEvent[]) => void;
}

/** The list of cards an opponent will cast at the player, each after a turn the player picks. */
export function SoloEvents({ events, checks, onChange }: SoloEventsProps) {
  const { t } = useTranslation("game");
  const headingId = useId();
  const full = events.length >= MAX_SOLO_EVENTS;

  return (
    <div className="flex flex-col gap-2">
      <span id={headingId} className="text-xs text-slate-400">{t("solo.events.title")}</span>
      {events.length > 0 && (
        <ul aria-labelledby={headingId} className="flex flex-col gap-3">
          {/* By position: a row keeps nothing of its own once the player has left its fields. */}
          {events.map((event, index) => (
            <SoloEventRow
              key={index}
              event={event}
              check={checks[index]}
              onChange={(changed) => onChange(events.map((other, i) => (i === index ? changed : other)))}
              onRemove={() => onChange(events.filter((_, i) => i !== index))}
            />
          ))}
        </ul>
      )}
      <button
        type="button"
        onClick={() => onChange([...events, NEW_EVENT])}
        disabled={full}
        className={menuButtonClass({ tone: "neutral", size: "xs", disabled: full, className: "self-start" })}
      >
        <span aria-hidden="true" className="mr-1">+</span>
        {t("solo.events.add")}
      </button>
      <p className="text-xs leading-5 text-slate-400">{t("solo.events.note")}</p>
    </div>
  );
}

interface SoloEventRowProps {
  event: SoloEvent;
  check: SoloEventCheck;
  onChange: (event: SoloEvent) => void;
  onRemove: () => void;
}

/** One line where there is room for it; in the setup page's side column the fields stand below each other. */
function SoloEventRow({ event, check, onChange, onRemove }: SoloEventRowProps) {
  const { t } = useTranslation("game");
  const messageId = useId();
  const message = CHECK_MESSAGES[check];

  return (
    <li className="flex flex-wrap items-center gap-1.5">
      <label className="flex items-center gap-2 text-xs text-slate-400">
        {t("solo.events.afterTurn")}
        <IntegerField
          value={event.afterTurn}
          min={firstEventTurn(event.kind)}
          max={LAST_EVENT_TURN}
          onCommit={(afterTurn) => onChange({ ...event, afterTurn })}
          className={`w-14 text-right ${FIELD_CLASS}`}
        />
      </label>
      <MenuSelect
        ariaLabel={t("solo.events.kind")}
        label={t(`solo.events.kinds.${event.kind}`)}
        selectedValue={event.kind}
        items={SOLO_EVENT_KINDS.map((kind) => ({ value: kind, label: t(`solo.events.kinds.${kind}`) }))}
        onSelect={(value) => {
          const kind = value as SoloEventKind;
          const afterTurn = Math.max(event.afterTurn, firstEventTurn(kind));
          onChange({ kind, afterTurn, card: SOLO_EVENT_CARDS[kind] });
        }}
        menuLayout="dropdown"
        fitContainer
        wrapperClassName="min-w-44 flex-1"
        className={FIELD_CLASS}
      />
      <div className="flex min-w-44 flex-1 items-center gap-1">
        <div className="min-w-0 flex-1">
          <CardNameAutocomplete
            value={event.card}
            onChange={(card) => onChange({ ...event, card })}
            ariaLabel={t("solo.events.card")}
            ariaDescribedBy={message ? messageId : undefined}
            inputClassName={`w-full ${FIELD_CLASS}`}
            optionClassName="px-2 py-1.5 text-sm"
          />
        </div>
        <button
          type="button"
          onClick={onRemove}
          aria-label={t("solo.events.remove")}
          className={menuButtonClass({ tone: "neutral", size: "icon", ghost: true, className: "shrink-0" })}
        >
          <span aria-hidden="true">×</span>
        </button>
      </div>
      {message && (
        <p id={messageId} className="w-full text-xs leading-5 text-amber-200">{t(message)}</p>
      )}
    </li>
  );
}
