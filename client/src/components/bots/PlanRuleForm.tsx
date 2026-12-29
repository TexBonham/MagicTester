import { useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import type { PlanChoices } from "../../services/botRuns";
import type { PlanRule, Until, Wanted } from "../../services/gamePlan";
import { menuButtonClass } from "../menu/buttonStyles";
import { MenuSelect } from "../ui/MenuSelect";
import { RULE_KINDS, wantedText } from "./planText";

export type ChoicesState =
  | { status: "reading" }
  | { status: "failed" }
  | { status: "read"; choices: PlanChoices };

const UNTILS = ["ItWins", "XIsAtLeast", "Creatures", "Turn"] as const satisfies readonly Until["type"][];

/** What the numbers of a rule begin with, as the text of their fields. */
const FIRST_NUMBERS = { x: "10", count: "5", turn: "8", life: "10" };
type NumberName = keyof typeof FIRST_NUMBERS;
/** More creatures, mana or life than this isn't a plan any more. */
const LARGEST_NUMBER = 999;

const FIELD_CLASS = "rounded-lg border border-gray-700 bg-gray-800/60 px-2 py-1 text-sm text-white";
const SELECT = { menuLayout: "dropdown", fitContainer: true, restoreFocusOnSelect: true, className: FIELD_CLASS } as const;

interface PlanRuleFormProps {
  choices: ChoicesState;
  /** The own turn that ends a game, the last one that a rule can wait for. */
  turnLimit: number;
  onReadAgain: () => void;
  onAdd: (rule: PlanRule) => void;
  onCancel: () => void;
}

/** A new rule: what the bot should do, then a card of the deck, then what else that kind of rule needs. */
export function PlanRuleForm({ choices, turnLimit, onReadAgain, onAdd, onCancel }: PlanRuleFormProps) {
  const { t } = useTranslation("game");
  const titleId = useId();
  const wantedId = useId();
  const rangeId = useId();
  const form = useRef<HTMLFormElement>(null);
  const [kind, setKind] = useState<PlanRule["type"] | null>(null);
  const [card, setCard] = useState<string | null>(null);
  const [wanted, setWanted] = useState<Wanted[]>([]);
  const [until, setUntil] = useState<Until["type"]>("ItWins");
  const [numbers, setNumbers] = useState(FIRST_NUMBERS);

  // The button that led here is gone.
  useEffect(() => form.current?.querySelector("button")?.focus(), []);

  const largest = (name: NumberName) => (name === "turn" ? turnLimit : LARGEST_NUMBER);
  /** The number in a field, or null when it isn't allowed. The text stays as it was typed, and no rule comes of it. */
  const read = (name: NumberName): number | null => {
    const number = numbers[name].trim() === "" ? NaN : Number(numbers[name]);
    return Number.isInteger(number) && number >= 1 && number <= largest(name) ? number : null;
  };
  const untilOf = (): Until | null => {
    const [x, count, turn] = [read("x"), read("count"), read("turn")];
    switch (until) {
      case "ItWins": return { type: until };
      case "XIsAtLeast": return x === null ? null : { type: until, x };
      case "Creatures": return count === null ? null : { type: until, count };
      case "Turn": return turn === null ? null : { type: until, turn };
    }
  };
  /** The rule as far as it is chosen, or null while something is missing. */
  const ruleOf = (): PlanRule | null => {
    if (kind === null) return null;
    if (kind === "FindFirst") return wanted.length > 0 ? { type: kind, wanted } : null;
    if (card === null) return null;
    switch (kind) {
      case "SaveUntil": {
        const then = untilOf();
        return then && { type: kind, card, until: then };
      }
      case "StopAtLife": {
        const life = read("life");
        return life === null ? null : { type: kind, card, life };
      }
      default: return { type: kind, card };
    }
  };
  const rule = ruleOf();

  const number = (name: NumberName, label: string) => {
    const isWrong = read(name) === null;
    return (
      <div className="flex flex-col gap-1">
        <label className="flex items-center justify-between gap-2 text-xs text-slate-400">
          {label}
          <input
            type="number" min={1} max={largest(name)} value={numbers[name]}
            aria-invalid={isWrong} aria-describedby={isWrong ? rangeId : undefined}
            onChange={(event) => {
              const { value } = event.currentTarget;
              setNumbers((before) => ({ ...before, [name]: value }));
            }}
            className={`w-16 text-right ${FIELD_CLASS}`}
          />
        </label>
        {isWrong && <p id={rangeId} className="text-xs leading-5 text-amber-200">{t("bots.setup.gamesRange", { max: largest(name) })}</p>}
      </div>
    );
  };

  return (
    <form
      ref={form}
      aria-labelledby={titleId}
      onSubmit={(event) => {
        event.preventDefault();
        if (rule) onAdd(rule);
      }}
      className="flex flex-col gap-3 rounded-lg border border-white/10 bg-white/[0.03] px-3 py-3"
    >
      <h5 id={titleId} className="text-xs font-semibold text-slate-200">{t("bots.plan.form.title")}</h5>
      <div className="flex flex-col gap-1.5">
        <MenuSelect
          {...SELECT}
          ariaLabel={t("bots.plan.form.kind")}
          label={kind ? t(`bots.plan.kinds.${kind}`) : t("bots.plan.form.chooseKind")}
          selectedValue={kind ?? undefined}
          items={RULE_KINDS.map((value) => ({ value, label: t(`bots.plan.kinds.${value}`) }))}
          onSelect={(value) => setKind(value as PlanRule["type"])}
        />
        {kind && <p className="text-xs leading-5 text-slate-400">{t(`bots.plan.meaning.${kind}`)}</p>}
      </div>

      <p role="status" className={kind && choices.status === "reading" ? "text-xs leading-5 text-slate-300" : "sr-only"}>
        {kind && choices.status === "reading" && t("bots.plan.form.reading")}
      </p>
      {kind && choices.status === "failed" && (
        <div role="alert" className="flex flex-col items-start gap-2 text-xs leading-5 text-amber-200">
          {t("bots.plan.form.readFailed")}
          <button type="button" onClick={onReadAgain} className={menuButtonClass({ tone: "neutral", size: "xs" })}>
            {t("bots.plan.form.tryAgain")}
          </button>
        </div>
      )}
      {kind && kind !== "FindFirst" && choices.status === "read" && (
        <MenuSelect
          {...SELECT}
          filterable
          filterPlaceholder={t("bots.plan.form.search")}
          noMatchesLabel={t("bots.plan.form.noMatches")}
          ariaLabel={t("bots.plan.form.card")}
          label={card ?? t("bots.plan.form.chooseCard")}
          selectedValue={card ?? undefined}
          items={choices.choices.cards.map((name) => ({ value: name, label: name }))}
          onSelect={setCard}
        />
      )}
      {kind === "FindFirst" && choices.status === "read" && (
        <div className="flex flex-col gap-1.5">
          <span id={wantedId} className="text-xs text-slate-400">{t("bots.plan.form.wanted")}</span>
          {wanted.length > 0 && (
            <ol aria-labelledby={wantedId} className="flex flex-col">
              {wanted.map((one, index) => (
                <li key={index} className="flex items-center justify-between gap-2 text-sm text-slate-100">
                  <span className="min-w-0 break-words">{wantedText(t, one)}</span>
                  <button
                    type="button"
                    aria-label={t("bots.plan.form.removeWanted", { wanted: wantedText(t, one) })}
                    onClick={() => {
                      setWanted(wanted.filter((_, other) => other !== index));
                      form.current?.querySelector<HTMLElement>("[data-add-wanted] button")?.focus();
                    }}
                    className={menuButtonClass({ tone: "neutral", size: "icon", ghost: true, className: "shrink-0" })}
                  >
                    <span aria-hidden="true">×</span>
                  </button>
                </li>
              ))}
            </ol>
          )}
          <div data-add-wanted="">
            <MenuSelect
              {...SELECT}
              filterable
              filterPlaceholder={t("bots.plan.form.search")}
              noMatchesLabel={t("bots.plan.form.noMatches")}
              label={t("bots.plan.form.addWanted")}
              groups={[
                { label: t("bots.plan.form.types"), items: choices.choices.subtypes.map((name) => ({ value: `type ${name}`, label: name })) },
                { label: t("bots.plan.form.cards"), items: choices.choices.cards.map((name) => ({ value: `card ${name}`, label: name })) },
              ]}
              onSelect={(value) => {
                const name = value.slice("type ".length);
                setWanted([...wanted, value.startsWith("type ") ? { type: "NewOfType", subtype: name } : { type: "Card", name }]);
              }}
            />
          </div>
        </div>
      )}

      {kind === "SaveUntil" && (
        <>
          <MenuSelect
            {...SELECT}
            ariaLabel={t("bots.plan.form.until")}
            label={t(`bots.plan.form.untils.${until}`)}
            selectedValue={until}
            items={UNTILS.map((value) => ({ value, label: t(`bots.plan.form.untils.${value}`) }))}
            onSelect={(value) => setUntil(value as Until["type"])}
          />
          {until === "XIsAtLeast" && number("x", t("bots.plan.form.x"))}
          {until === "Creatures" && number("count", t("bots.plan.form.creatures"))}
          {until === "Turn" && number("turn", t("bots.plan.form.turn"))}
          {/* A turn is sure to come. Anything else may never happen, and the bot doesn't wait for it forever. */}
          {until !== "Turn" && <p className="text-xs leading-5 text-slate-400">{t("bots.plan.form.notForever")}</p>}
        </>
      )}
      {kind === "StopAtLife" && number("life", t("bots.plan.form.life"))}

      <div className="flex gap-2">
        <button
          type="submit"
          disabled={rule === null}
          className={menuButtonClass({ tone: "emerald", size: "xs", disabled: rule === null })}
        >
          {t("bots.plan.form.done")}
        </button>
        <button type="button" onClick={onCancel} className={menuButtonClass({ tone: "neutral", size: "xs" })}>
          {t("bots.plan.form.cancel")}
        </button>
      </div>
    </form>
  );
}
