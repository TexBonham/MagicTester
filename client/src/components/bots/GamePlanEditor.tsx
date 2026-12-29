import { useEffect, useId, useRef, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";

import type { DeckPlan } from "../../hooks/useGamePlan";
import type { PlanChoices } from "../../services/botRuns";
import { isKnownRule, type GamePlan, type PlanRule } from "../../services/gamePlan";
import { menuButtonClass } from "../menu/buttonStyles";
import { SoloNotice } from "../solo/SoloCardCheck";
import { ConfirmDialog } from "../ui/ConfirmDialog";
import { PlanRuleForm, type ChoicesState } from "./PlanRuleForm";
import { kindText, ruleText, ruleWords } from "./planText";

/** Whether the next run is played with the deck's plan. */
export type PlanUse = "with" | "without";

export type SuggestionOutcome = { type: "Suggested"; plan: GamePlan } | { type: "Failed"; reason: ReactNode };

export interface GamePlanEditorProps {
  gamePlan: DeckPlan;
  use: PlanUse;
  /** The own turn that ends a game. */
  turnLimit: number;
  /** The most rules that the program takes; undefined when it doesn't say. */
  maxRules: number | undefined;
  /** Whether the program can be asked just now. */
  answers: boolean;
  onChange: (plan: GamePlan) => void;
  onUse: (use: PlanUse) => void;
  /** Has the program say what a rule can name, and what these rules name in vain. Rejects when no answer comes. */
  loadChoices: (rules: PlanRule[]) => Promise<PlanChoices>;
  suggest: () => Promise<SuggestionOutcome>;
}

/**
 * The box "Game plan" of one deck: its rules in words, the first one before the others, and ways to add, move and
 * remove them or to have the program suggest some. For another deck it has to be another one (`key`).
 */
export function GamePlanEditor({
  gamePlan, use, turnLimit, maxRules, answers, onChange, onUse, loadChoices, suggest,
}: GamePlanEditorProps) {
  const { t } = useTranslation("game");
  const { deckName, plan, keeping } = gamePlan;
  const titleId = useId();
  const useName = useId();
  const limitId = useId();
  const box = useRef<HTMLElement>(null);
  const [adding, setAdding] = useState(false);
  const [asksToReplace, setAsksToReplace] = useState(false);
  const [suggesting, setSuggesting] = useState(false);
  const [problem, setProblem] = useState<ReactNode>(null);
  // Counted, so that the same words said twice are two changes.
  const [said, setSaid] = useState<{ text: string; count: number } | null>(null);
  const say = (text: string) => setSaid((before) => ({ text, count: (before?.count ?? 0) + 1 }));
  const { rules } = plan;
  // A plan that comes from elsewhere can have more.
  const isFull = maxRules !== undefined && rules.length >= maxRules;
  // The program reads all its cards for the first question, so none is asked without need.
  const { choices, missing, readAgain } = useChoices(gamePlan, rules.length > 0 || adding, answers, loadChoices);

  // Where the keyboard goes when the button it was on is gone, once the new list is there.
  const focusNext = useRef<string | null>(null);
  useEffect(() => {
    if (focusNext.current === null) return;
    box.current?.querySelector<HTMLElement>(focusNext.current)?.focus();
    focusNext.current = null;
  });
  const isThere = useRef(true);
  useEffect(() => {
    isThere.current = true;
    return () => {
      isThere.current = false;
    };
  }, []);

  const add = (rule: PlanRule) => {
    onChange({ rules: [...rules, rule] });
    setAdding(false);
    focusNext.current = "[data-add]";
    say(t("bots.plan.said.added", { rule: ruleText(t, rule) }));
  };
  const remove = (index: number) => {
    onChange({ rules: rules.filter((_, other) => other !== index) });
    focusNext.current = rules.length === 1 ? "[data-add]" : `[data-remove="${Math.min(index, rules.length - 2)}"]`;
    say(t("bots.plan.said.removed", { rule: ruleText(t, rules[index]) }));
  };
  const moveUp = (index: number) => {
    if (index === 0) return;
    const moved = [...rules];
    [moved[index - 1], moved[index]] = [moved[index], moved[index - 1]];
    onChange({ rules: moved });
    // The keyboard stays with the rule.
    focusNext.current = `[data-up="${index - 1}"]`;
    say(t("bots.plan.said.moved", { rule: ruleText(t, rules[index]), place: index }));
  };
  const askForSuggestion = async () => {
    setAsksToReplace(false);
    setProblem(null);
    setSuggesting(true);
    say(t("bots.plan.suggesting"));
    const outcome = await suggest();
    // Another deck was chosen in the meantime.
    if (!isThere.current) return;
    setSuggesting(false);
    if (outcome.type === "Failed") {
      setSaid(null);
      setProblem(outcome.reason);
    } else if (outcome.plan.rules.length === 0) {
      say(t("bots.plan.said.nothingSuggested"));
    } else {
      onChange(outcome.plan);
      say(t("bots.plan.said.suggested", { count: outcome.plan.rules.length }));
    }
  };
  const canSuggest = answers && !suggesting && !adding;

  return (
    <section ref={box} aria-labelledby={titleId} className="flex flex-col gap-3 rounded-[10px] border border-white/10 bg-black/18 px-3 py-3">
      <div className="flex items-baseline justify-between gap-3">
        <h4 id={titleId} className="shrink-0 text-sm font-semibold text-white">{t("bots.plan.title")}</h4>
        <span className="min-w-0 truncate text-xs text-slate-400" title={deckName}>{deckName}</span>
      </div>

      {rules.length === 0
        ? <p className="text-xs leading-5 text-slate-400">{t("bots.plan.none")}</p>
        : (
          <ol aria-label={t("bots.plan.rules")} className="flex flex-col gap-2.5">
            {/* By position: a row keeps nothing of its own. */}
            {rules.map((rule, index) => (
              <RuleRow
                key={index} rule={rule} index={index} missing={missing.get(rule) ?? []} locked={suggesting}
                onMoveUp={() => moveUp(index)} onRemove={() => remove(index)}
              />
            ))}
          </ol>
        )}

      {/* Always there, or a screen reader would miss what appears in it. Only what is new in it is read out. */}
      <div role="status" aria-atomic="false" className={said || (keeping !== "withDeck" && rules.length > 0) ? "flex flex-col gap-1 text-xs leading-5" : "sr-only"}>
        {said && <p key={said.count} className="break-words text-slate-300">{said.text}</p>}
        {keeping !== "withDeck" && rules.length > 0 && <p className="text-amber-200">{t(`bots.plan.kept.${keeping}`)}</p>}
      </div>
      {problem && <SoloNotice>{problem}</SoloNotice>}

      {adding ? (
        <PlanRuleForm
          choices={choices}
          turnLimit={turnLimit}
          onReadAgain={readAgain}
          onAdd={add}
          onCancel={() => {
            setAdding(false);
            focusNext.current = "[data-add]";
          }}
        />
      ) : (
        <div className="flex flex-wrap gap-2">
          <button
            type="button"
            data-add=""
            disabled={suggesting}
            // Not `disabled`: the keyboard comes here from the last rule that was added.
            aria-disabled={isFull}
            aria-describedby={isFull ? limitId : undefined}
            onClick={() => {
              if (isFull) return;
              setSaid(null);
              setAdding(true);
            }}
            className={menuButtonClass({ tone: "neutral", size: "xs", disabled: suggesting || isFull })}
          >
            <span aria-hidden="true" className="mr-1">+</span>
            {t("bots.plan.add")}
          </button>
          {/* Not `disabled` while the program thinks: the keyboard is on it. */}
          <button
            type="button"
            aria-disabled={!canSuggest}
            onClick={() => {
              if (!canSuggest) return;
              if (rules.length > 0) setAsksToReplace(true);
              else void askForSuggestion();
            }}
            className={menuButtonClass({ tone: "neutral", size: "xs", disabled: !canSuggest })}
          >
            {t("bots.plan.suggest")}
          </button>
        </div>
      )}

      {isFull && (
        <p id={limitId} className={`text-xs leading-5 ${rules.length > maxRules ? "text-amber-200" : "text-slate-400"}`}>
          {t("bots.plan.limit", { max: maxRules })}
        </p>
      )}

      {rules.length > 0 && (
        <fieldset className="flex flex-col gap-1.5 border-t border-white/10 pt-3 text-sm text-slate-200">
          <legend className="sr-only">{t("bots.plan.use")}</legend>
          {(["with", "without"] as const).map((value) => (
            <label key={value} className="flex min-h-6 cursor-pointer items-center gap-2">
              <input
                type="radio" name={useName} value={value} checked={use === value} onChange={() => onUse(value)}
                className="h-4 w-4 accent-indigo-500"
              />
              {t(`bots.plan.${value}`)}
            </label>
          ))}
        </fieldset>
      )}

      <ConfirmDialog
        open={asksToReplace}
        title={t("bots.plan.replace.title")}
        message={t("bots.plan.replace.message", { count: rules.length })}
        confirmLabel={t("bots.plan.replace.confirm")}
        onConfirm={() => void askForSuggestion()}
        onCancel={() => setAsksToReplace(false)}
      />
    </section>
  );
}

interface ProgramAnswer {
  choices: PlanChoices;
  missing: ReadonlyMap<PlanRule, readonly string[]>;
}

const NOTHING_MISSING: ProgramAnswer["missing"] = new Map();

/** What the program finds in the deck, and what the plan names in vain: asked when it is needed, and after each change. */
function useChoices(
  gamePlan: DeckPlan, needed: boolean, answers: boolean, load: GamePlanEditorProps["loadChoices"],
): { choices: ChoicesState; missing: ProgramAnswer["missing"]; readAgain: () => void } {
  // Stays until the next answer: a rule keeps its note while it is moved.
  const [answer, setAnswer] = useState<ProgramAnswer | null>(null);
  const [failedFor, setFailedFor] = useState<DeckPlan | null>(null);
  const latestLoad = useRef(load);
  useEffect(() => {
    latestLoad.current = load;
  });
  const due = needed && answers && failedFor !== gamePlan;
  useEffect(() => {
    if (!due) return;
    let over = false;
    // A rule that this version doesn't know would be refused together with all others.
    const rules = gamePlan.plan.rules.filter(isKnownRule);
    latestLoad.current(rules).then(
      (choices) => {
        if (!over) setAnswer({ choices, missing: new Map(rules.map((rule, index) => [rule, choices.missing[index] ?? []])) });
      },
      () => {
        if (!over) setFailedFor(gamePlan);
      },
    );
    return () => {
      over = true;
    };
  }, [due, gamePlan]);
  return {
    choices: answer ? { status: "read", choices: answer.choices } : { status: failedFor === gamePlan ? "failed" : "reading" },
    missing: answer?.missing ?? NOTHING_MISSING,
    readAgain: () => setFailedFor(null),
  };
}

interface RuleRowProps {
  rule: PlanRule;
  index: number;
  /** What it names and the deck hasn't. */
  missing: readonly string[];
  locked: boolean;
  onMoveUp: () => void;
  onRemove: () => void;
}

function RuleRow({ rule, index, missing, locked, onMoveUp, onRemove }: RuleRowProps) {
  const { t } = useTranslation("game");
  const name = ruleText(t, rule);
  const isFirst = index === 0;
  return (
    <li className="flex items-start gap-1">
      <div className="min-w-0 flex-1">
        <span className="block text-xs leading-5 text-slate-400">{kindText(t, rule)}</span>
        <span className={`block text-sm leading-5 break-words ${isKnownRule(rule) ? "text-slate-100" : "text-amber-200"}`}>
          {ruleWords(t, rule)}
        </span>
        {missing.length > 0 && (
          <span className="mt-0.5 block text-xs leading-5 break-words text-amber-200">
            {t("bots.plan.missing", { cards: missing.join(", ") })}
          </span>
        )}
      </div>
      {/* The first one can't go higher, but keeps the keyboard that has moved it there. */}
      <button
        type="button"
        data-up={index}
        aria-label={t("bots.plan.moveUp", { rule: name })}
        aria-disabled={isFirst || locked}
        onClick={() => !isFirst && !locked && onMoveUp()}
        className={menuButtonClass({ tone: "neutral", size: "icon", ghost: true, disabled: isFirst || locked, className: "shrink-0" })}
      >
        <span aria-hidden="true">↑</span>
      </button>
      <button
        type="button"
        data-remove={index}
        aria-label={t("bots.plan.remove", { rule: name })}
        disabled={locked}
        onClick={onRemove}
        className={menuButtonClass({ tone: "neutral", size: "icon", ghost: true, disabled: locked, className: "shrink-0" })}
      >
        <span aria-hidden="true">×</span>
      </button>
    </li>
  );
}
