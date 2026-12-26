import { useTranslation } from "react-i18next";

import type { PlayerId } from "../../adapter/types.ts";
import type { PriorityDecision as Priority, WaitingDecision as Waiting, PassingRequest } from "../../game/decision/useActionDecision.ts";
import type { DisplayStackEntry } from "../../game/decision/useDisplayStack.ts";
import { goToAttack } from "../../game/goToAttack.ts";
import { usePlayerId } from "../../hooks/usePlayerId.ts";
import { useGameStore } from "../../stores/gameStore.ts";
import { ManaCostSymbols } from "../mana/ManaCostSymbols.tsx";
import { RichLabel } from "../mana/RichLabel.tsx";
import { LastLifeWarning } from "../modal/LastLifeWarning.tsx";
import { useCardNames, useNameList } from "./cardNames.ts";
import { BoxText, DecisionCard, type BoxAction, type MainAction } from "./DecisionCard.tsx";
import { usePlayableCards } from "./heldCards.ts";
import { shortName } from "./playerFacts.ts";
import { useSeatNames } from "./seatNames.ts";
import { STEPS, useTurnText } from "./turnSteps.ts";
import type { UndoAction } from "./useUndo.ts";

/** So many answers are named; more are only counted. */
const NAMED_ANSWERS = 3;
/** So many targets are named in the title. The stack below names them all. */
const NAMED_TARGETS = 2;

interface PriorityDecisionProps {
  decision: Priority;
  /** What resolves next; undefined while the stack is empty. */
  top: DisplayStackEntry | undefined;
  /** Null while there is nothing to take back. */
  undo: UndoAction | null;
}

/** A moment in which the player can play something, or let the game go on. */
export function PriorityDecision({ decision, top, undo }: PriorityDecisionProps) {
  const moment = useMomentText();
  const stackTitle = useStackTitle();
  const { main, second } = usePassButtons(decision, useQuestion(top), top !== undefined ? undo : null);
  return (
    <DecisionCard
      title={top ? stackTitle(top) : moment}
      main={main}
      second={second}
      more={decision.offers.map(({ id, cost, warning, ...offer }) => ({
        ...offer,
        action: `offer-${id}`,
        extra: (
          <>
            {cost && <ManaCostSymbols cost={cost} size="xs" className="ml-1.5 inline-flex gap-0.5 align-middle" />}
            <LastLifeWarning text={warning} />
          </>
        ),
      }))}
    >
      {top ? <AnswerText top={top} pass={decision.pass.label} /> : <PlayableText />}
    </DecisionCard>
  );
}

/**
 * What a pass answers, for `QuestionGuard`: a double click answers once. An opponent's spell or ability is a question of
 * its own each time. The player's own of one name are the same question, to be clicked through as fast as they come.
 */
function useQuestion(top: DisplayStackEntry | undefined): string {
  const me = usePlayerId();
  const turn = useGameStore((s) => s.gameState?.turn_number);
  const phase = useGameStore((s) => s.gameState?.phase);
  if (!top) return `turn ${turn} ${phase}`;
  return top.controller === me ? `own ${top.name}` : `entry ${top.memberIds.at(-1)}`;
}

/** The game goes on, or stops going on. In a window with a stack, Undo stands beside Resolve. */
function usePassButtons(
  { window, pass, turn: end, passing }: Priority, question: string, undo: UndoAction | null,
): { main: MainAction | null; second: BoxAction | null } {
  const { t } = useTranslation("game");
  const canAttack = useGameStore((s) => {
    const ready = s.gameState?.derived?.combat_ready;
    return ready?.role === "Attack" && ready.creatures.length > 0;
  });
  const leadsToAttack = pass.leadsTo.type === "Step" && (pass.leadsTo.data === "BeginCombat" || pass.leadsTo.data === "DeclareAttackers");
  const attacks = canAttack && leadsToAttack;
  // "Attack" goes straight to the choice of attackers. Where the game has stopped on the way, the pass alone leads there.
  const onTheWay = useGameStore((s) => s.gameState?.phase === "BeginCombat");
  const main: MainAction = {
    ...pass,
    ...(attacks && !onTheWay && { press: () => void goToAttack() }),
    action: `${attacks ? "attack" : pass.label}, ${question}`,
    label: !attacks ? pass.label : onTheWay ? t("solo.table.decide.toAttackers") : t("solo.table.decide.attack"),
    goes: window === "stack" ? "resolve" : "on",
  };
  const stop = passing?.stop ?? (end?.action === "stopPassing" ? end : null);
  if (stop) return { main, second: { ...stop, action: "stopPassing", label: t("actionButton.stopPassing") } };
  if (undo) return { main, second: undo };
  if (!end) return { main, second: null };
  const turn = { ...end, action: `${end.action}, ${question}` };
  // The pass that leads to the next turn and the end of this one are the same thing: once is enough.
  if (pass.leadsTo.type === "NextTurn" && !turn.disabled) return { main: { ...turn, goes: "on" }, second: null };
  return { main, second: turn };
}

/** "Your main phase", or whose turn it is and at which step. */
function useMomentText(): string {
  const { t } = useTranslation("game");
  const turn = useTurnText();
  const me = usePlayerId();
  const phase = useGameStore((s) => s.gameState?.phase);
  const mine = useGameStore((s) => s.gameState?.active_player === me);
  const begun = useGameStore((s) => s.gameState?.derived?.turn !== undefined);
  const step = STEPS.find(({ phases }) => phases.some((member) => member === phase));
  if (!begun || !step) return turn;
  if (mine && (step.name === "main1" || step.name === "main2")) return t("solo.table.decide.yourMain");
  return t("solo.table.decide.step", { turn, step: t(`solo.table.steps.${step.name}`) });
}

/** Who does what, and at whom or what. */
function useStackTitle(): (top: DisplayStackEntry) => string {
  const { t } = useTranslation("game");
  const me = usePlayerId();
  const nameOf = useSeatNames();
  const list = useNameList();
  const targetName = (id: PlayerId, mine: boolean) =>
    id !== me ? nameOf(id) : mine ? t("solo.table.decide.onYourself") : t("solo.table.decide.onYou");
  return ({ controller, kind, name: card, targets, targetRefs }) => {
    const mine = controller === me;
    const name = nameOf(controller);
    if (kind.type === "Ability") return mine ? t("solo.table.decide.yourAbility", { card }) : t("solo.table.decide.ability", { name, card });
    if (targets.length === 0) return mine ? t("solo.table.decide.youCast", { card }) : t("solo.table.decide.casts", { name, card });
    const aimedAt = targets.length > NAMED_TARGETS
      ? t("solo.table.decide.targets", { count: targets.length })
      : list(targets.map((target, index) => {
          const ref = targetRefs[index];
          return "Player" in ref ? targetName(ref.Player, mine) : shortName(target);
        }));
    return mine
      ? t("solo.table.decide.youCastOn", { card, targets: aimedAt })
      : t("solo.table.decide.castsOn", { name, card, targets: aimedAt });
  };
}

function PlayableText() {
  const { t } = useTranslation("game");
  const { length: count } = usePlayableCards(usePlayerId());
  return <BoxText>{count === 0 ? t("solo.table.decide.canPlayNone") : t("solo.table.decide.canPlay", { count })}</BoxText>;
}

/** What the top of the stack does, where its name doesn't say it, and what can be played before it does. */
function AnswerText({ top: { controller, kind }, pass }: { top: DisplayStackEntry; pass: string }) {
  const { t } = useTranslation("game");
  const me = usePlayerId();
  const namesOf = useCardNames();
  const list = useNameList();
  const answers = usePlayableCards(me);
  const named = namesOf(answers);
  const text = controller === me ? t("solo.table.decide.yourOwn", { button: pass })
    : answers.length === 0 ? t("solo.table.decide.answerNone")
    : named.length <= NAMED_ANSWERS ? t("solo.table.decide.answerWith", { cards: list(named, "or") })
    : t("solo.table.decide.answerCount", { count: answers.length });
  return (
    <>
      {kind.type === "Ability" && kind.description && <p className="text-table-text"><RichLabel text={kind.description} size="xs" /></p>}
      <BoxText>{text}</BoxText>
    </>
  );
}

/** Another player acts, or the game works: the buttons keep their places, so that nothing jumps. */
export function WaitingDecision({ decision: { label, turn } }: { decision: Waiting }) {
  const { t } = useTranslation("game");
  const moment = useMomentText();
  return (
    <DecisionCard title={moment} main={{ label, disabled: true, press: () => {}, action: "idle", goes: "on" }} second={turn && { ...turn, disabled: true }}>
      <BoxText>{t("solo.table.decide.waiting")}</BoxText>
    </DecisionCard>
  );
}

/** The game passes for the player, as asked. */
export function PassingDecision({ request }: { request: PassingRequest }) {
  const { t } = useTranslation("game");
  return (
    <DecisionCard
      title={t(request.type === "run" ? "solo.table.decide.passingStack" : "solo.table.decide.passingTurn")}
      main={request.stop && { ...request.stop, action: "stopPassing", goes: "on", label: t("actionButton.stopPassing") }}
    >
      <BoxText>{t("solo.table.decide.passingText")}</BoxText>
    </DecisionCard>
  );
}
