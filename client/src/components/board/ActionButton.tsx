import { useId, useRef, type ReactNode } from "react";
import { useTranslation } from "react-i18next";

import type { DecisionButton } from "../../game/decision/decisionButton.ts";
import {
  useActionDecision,
  type OfferButton,
  type PassingRequest,
  type PriorityDecision,
  type TurnButton,
  type TwoPressButton,
} from "../../game/decision/useActionDecision.ts";
import { useCanActForWaitingState } from "../../hooks/usePlayerId.ts";
import { usePriorityAttentionClass } from "../../hooks/usePriorityAttention.ts";
import { useCornerMotion } from "./useCornerMotion.ts";
import { useCornerPressGuard } from "./useCornerPressGuard.ts";
import { GameplayTooltip } from "../ui/GameplayTooltip.tsx";
import { AttackTargetPicker } from "../controls/AttackTargetPicker.tsx";
import { ManaCostSymbols } from "../mana/ManaCostSymbols.tsx";

// The corner's controls are solid buttons with no box around them: the main
// action, then a row of smaller ones. Their colours are local so the shared
// game-button tones stay as they are.
const CORNER_TONE = {
  resolve: "[--corner-idle-fill:var(--color-emerald-600)] [--corner-edge:color-mix(in_oklab,var(--color-emerald-300)_50%,transparent)] [--corner-idle-ink:#c2c2c2] bg-[#006b48] text-white hover:bg-[#006f4a]",
  step: "[--corner-idle-fill:var(--color-blue-600)] [--corner-edge:color-mix(in_oklab,var(--color-blue-300)_50%,transparent)] [--corner-idle-ink:#a4a4a4] bg-blue-600 text-white hover:bg-[#246ad6]",
  amber: "[--corner-idle-fill:var(--color-amber-600)] [--corner-edge:color-mix(in_oklab,var(--color-amber-200)_60%,transparent)] [--corner-idle-ink:#c4c4c4] bg-[#934a00] text-white hover:bg-[#8c5500]",
  secondary: "[--corner-idle-fill:var(--color-slate-700)] [--corner-edge:color-mix(in_oklab,white_20%,transparent)] [--corner-idle-ink:#858891] bg-slate-700 text-slate-50 hover:bg-slate-600",
  stop: "[--corner-idle-fill:var(--color-orange-600)] [--corner-edge:color-mix(in_oklab,var(--color-orange-200)_60%,transparent)] [--corner-idle-ink:#a3a3a3] bg-[#cf3f00] text-white hover:bg-[#c65100]",
} as const;

const CORNER_SIZE = {
  primary: "corner-action-primary",
  secondary: "corner-action-secondary-button",
} as const;

function cornerButtonClass(
  tone: keyof typeof CORNER_TONE,
  size: keyof typeof CORNER_SIZE,
  disabled: boolean,
  className = "",
): string {
  return `corner-action-button group relative inline-flex min-w-0 cursor-pointer items-center justify-center rounded-lg border border-solid border-(--corner-edge) px-1.5 text-center font-semibold [overflow-wrap:normal] transition-colors duration-150 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-white/60 focus-visible:ring-inset ${CORNER_TONE[tone]} ${CORNER_SIZE[size]}${disabled ? " pointer-events-none" : ""}${className ? ` ${className}` : ""}`;
}

/**
 * A button's place in the panel, the action a press on it takes and what it shows: `useCornerMotion` moves and crossfades
 * by place and face, `useCornerPressGuard` tells actions apart.
 */
function corner(slot: "main" | "turn" | "all" | "note" | `offer-${string}`, press: string, label: string, tone: string) {
  return { "data-corner-slot": slot, "data-corner-press": press, "data-corner-face": `${tone} ${label}` };
}

function CornerLabel({ children }: { children: ReactNode }) {
  return <span data-corner-label="" className="corner-action-label">{children}</span>;
}

/** The colour of the pass: each label keeps one, and a plain pass is blue whether or not a stack waits. */
const PASS_TONE = {
  Resolve: "resolve",
  NextTurn: "amber",
  Step: "step",
  Unknown: "step",
} as const satisfies Record<PriorityDecision["pass"]["leadsTo"]["type"], keyof typeof CORNER_TONE>;

/**
 * The corner's main buttons. What they say and do is `useActionDecision`'s; here is how they look,
 * move and guard a press.
 */
export function ActionButton() {
  const { t } = useTranslation("game");
  const panelRef = useRef<HTMLDivElement>(null);
  useCornerMotion(panelRef);
  const pressGuard = useCornerPressGuard();
  const priorityTooltipId = useId();
  const resolveTooltipId = useId();
  const resolveAllTooltipId = useId();
  const passToEndTooltipId = useId();
  const decision = useActionDecision();
  const attentionClass = usePriorityAttentionClass(useCanActForWaitingState());
  // The picker returns focus here on Cancel even when Safari's pointer
  // activation left the button unfocused.
  const confirmAttackersRef = useRef<HTMLButtonElement>(null);

  const noneButton = (none: TwoPressButton, press: "attackNone" | "blockNone") => (
    <button {...corner("main", none.stage === "confirm" ? `${press}Confirm` : press, none.stage, "secondary")}
      data-corner-guard-keys=""
      disabled={none.disabled}
      onClick={none.press}
      className={cornerButtonClass("secondary", "primary", none.disabled)}
    >
      <CornerLabel>{none.label}</CornerLabel>
    </button>
  );

  const plainButton = (press: "clearAttackers" | "attackAll" | "resetBlocks", action: DecisionButton, tone: "amber" | "secondary") => (
    <button {...corner("turn", press, press, tone)}
      disabled={action.disabled}
      onClick={action.press}
      className={cornerButtonClass(tone, "secondary", action.disabled)}
    >
      <CornerLabel>{action.label}</CornerLabel>
    </button>
  );

  // The same buttons stand in an ordinary priority window and, with nothing to press, while waiting.
  const idle = decision.type === "waiting";
  const endTurnButton = (endTurn: TurnButton) => {
    const words = endTurn.label.split(" ");
    const last = words.pop() ?? "";
    const head = words.length > 0 ? `${words.join(" ")} ` : "";
    return (
      <button {...corner("turn", "endTurn", endTurn.label, endTurn.disabled ? "dim" : "secondary")}
        disabled={endTurn.disabled}
        onClick={idle ? undefined : endTurn.press}
        aria-describedby={idle ? undefined : passToEndTooltipId}
        className={cornerButtonClass("secondary", "secondary", endTurn.disabled, "corner-action-turn")}
      >
        <CornerLabel>
          {head}
          {/* The arrow stays with the last word, so it never wraps onto a line alone. */}
          <span className="whitespace-nowrap">
            {last}
            <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 20 20" fill="currentColor" className="ml-[0.25em] inline-block size-3 align-text-bottom" aria-hidden>
              <path fillRule="evenodd" d="M2 10a.75.75 0 0 1 .75-.75h12.59l-2.1-1.95a.75.75 0 1 1 1.02-1.1l3.5 3.25a.75.75 0 0 1 0 1.1l-3.5 3.25a.75.75 0 1 1-1.02-1.1l2.1-1.95H2.75A.75.75 0 0 1 2 10Z" clipRule="evenodd" />
            </svg>
          </span>
        </CornerLabel>
        {!idle && (
          <GameplayTooltip id={passToEndTooltipId} className="w-56">
            {t("actionButton.passToEndTooltip")}
          </GameplayTooltip>
        )}
      </button>
    );
  };
  // Cancelling a Pass turn keeps the place of the button that armed it.
  const stopPassingButton = (stop: DecisionButton) => (
    <button {...corner("turn", "stopPassing", stop.label, stop.disabled ? "dim" : "stop")}
      disabled={stop.disabled}
      onClick={stop.press}
      className={cornerButtonClass("stop", "secondary", stop.disabled)}
    >
      <CornerLabel>{stop.label}</CornerLabel>
    </button>
  );
  // The Resolve All run's cancel is its own main button when nothing else is.
  const cancelRunButton = (stop: DecisionButton, size: keyof typeof CORNER_SIZE) => (
    <button {...corner(size === "secondary" ? "all" : "main", "cancelRun", stop.label, stop.disabled ? "dim" : "stop")}
      disabled={stop.disabled}
      onClick={stop.press}
      className={cornerButtonClass("stop", size, stop.disabled)}
    >
      <CornerLabel>{stop.label}</CornerLabel>
    </button>
  );
  const passingNote = (label: string, slot: "main" | "note" | "all") => (
    <div
      data-corner-slot={slot}
      data-corner-face="note"
      role="status"
      className={`corner-action-button corner-action-note ${slot === "main" ? CORNER_SIZE.primary : CORNER_SIZE.secondary} flex min-w-0 !flex-row items-center justify-center gap-[3.5px] rounded-lg border border-amber-300/25 bg-amber-950/40 px-1.5 text-center font-semibold [overflow-wrap:normal] leading-tight text-amber-200`}
    >
      <CornerLabel>
        <span className="inline-flex items-center gap-[3.5px]">
          <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 20 20" fill="currentColor" className="size-3 shrink-0 animate-spin" aria-hidden>
            <path fillRule="evenodd" d="M15.312 11.424a5.5 5.5 0 0 1-9.201 2.466l-.312-.311h2.451a.75.75 0 0 0 0-1.5H4.5a.75.75 0 0 0-.75.75v3.75a.75.75 0 0 0 1.5 0v-2.033l.364.363a7 7 0 0 0 11.712-3.138.75.75 0 0 0-1.449-.39Zm-10.624-2.85a5.5 5.5 0 0 1 9.201-2.465l.312.31H11.75a.75.75 0 0 0 0 1.5h3.75a.75.75 0 0 0 .75-.75V3.42a.75.75 0 0 0-1.5 0v2.033l-.364.364A7 7 0 0 0 3.074 8.227a.75.75 0 0 0 1.449.39l.165-.044Z" clipRule="evenodd" />
          </svg>
          {label}
        </span>
      </CornerLabel>
    </div>
  );
  const passingBesidePass = (passing: PassingRequest, window: PriorityDecision["window"]) => {
    if (passing.type === "run") return cancelRunButton(passing.stop, "secondary");
    return passing.stop ? stopPassingButton(passing.stop) : passingNote(passing.label, window === "stack" ? "note" : "all");
  };
  const resolveAllButton = (resolveAll: DecisionButton) => (
    <button {...corner("all", "resolveAll", resolveAll.label, resolveAll.disabled ? "dim" : "secondary")}
      disabled={resolveAll.disabled}
      onClick={idle ? undefined : resolveAll.press}
      aria-describedby={idle ? undefined : resolveAllTooltipId}
      className={cornerButtonClass("secondary", "secondary", resolveAll.disabled)}
    >
      <CornerLabel>{resolveAll.label}</CornerLabel>
      {!idle && (
        <GameplayTooltip id={resolveAllTooltipId}>
          {t("actionButton.resolveAllTooltip")}
        </GameplayTooltip>
      )}
    </button>
  );
  const passButton = ({ pass, window }: PriorityDecision) => {
    const tone = PASS_TONE[pass.leadsTo.type];
    const descriptionId = window === "stack" ? resolveTooltipId : priorityTooltipId;
    return (
      <button {...corner("main", pass.label, pass.label, pass.disabled ? "dim" : tone)}
        disabled={pass.disabled}
        onClick={pass.press}
        aria-describedby={descriptionId}
        className={cornerButtonClass(tone, "primary", pass.disabled, attentionClass)}
      >
        <CornerLabel>{pass.label}</CornerLabel>
        <GameplayTooltip id={descriptionId}>
          {window === "stack" ? t("actionButton.resolveTooltip") : t("actionButton.priorityTooltip")}
        </GameplayTooltip>
      </button>
    );
  };
  const warning = (offer: OfferButton) => offer.warning && <span className="block">{offer.warning}</span>;
  const offerButton = (offer: OfferButton) => (
    <button
      key={offer.id}
      {...corner(`offer-${offer.id}`, offer.cost ? `offer-${offer.id}` : offer.id, offer.label, offer.disabled ? "dim" : "amber")}
      disabled={offer.disabled}
      onClick={offer.press}
      className={cornerButtonClass("amber", "secondary", offer.disabled, "corner-action-offer")}
      title={offer.label}
    >
      {offer.cost ? (
        <span data-corner-label="" className="corner-action-offer-label inline-flex min-w-0 items-center gap-1">
          {/* Every offer is its own full-width row: the whole name wraps at spaces
              and the cost sits beside it, so neither is ever cut. */}
          <span className="corner-action-offer-text min-w-0">
            {offer.label.replace(/\s+—$/, "\u00a0—")}
            {warning(offer)}
          </span>
          <ManaCostSymbols cost={offer.cost} size="xs" className="inline-flex shrink-0 items-center gap-0.5" />
        </span>
      ) : (
        <span data-corner-label="" className="corner-action-offer-label corner-action-offer-plain inline-flex min-w-0 items-center gap-0.5">
          <span className="corner-action-offer-text min-w-0">
            {offer.label}
            {warning(offer)}
          </span>
        </span>
      )}
    </button>
  );

  return (
    <>
      <div ref={panelRef} className="corner-action-panel rounded-[9px] border border-white/10 bg-slate-950/92 shadow-[0_12px_32px_rgba(15,23,42,0.45)]" data-action-button-panel {...pressGuard}>
        {/* Each kind of decision keeps its own place, so a button that stays (the pass while the answer
            is another player's, say) stays the same element, with its focus. */}
        {decision.type === "attack" && (
          <>
            {decision.attackers.length > 0 ? (
              <button {...corner("main", "confirmAttackers", String(decision.attackers.length), "resolve")}
                ref={confirmAttackersRef}
                disabled={decision.disabled}
                onClick={() => decision.confirm()}
                className={cornerButtonClass("resolve", "primary", decision.disabled)}
              >
                <CornerLabel>{decision.confirmLabel}</CornerLabel>
              </button>
            ) : noneButton(decision.none, "attackNone")}
            <div className="corner-action-secondary">
              {decision.attackers.length > 0
                ? plainButton("clearAttackers", decision.clear, "amber")
                : plainButton("attackAll", decision.all, "amber")}
            </div>
          </>
        )}

        {decision.type === "block" && (
          <>
            {decision.blocks.length > 0 ? (
              <>
                <button {...corner("main", "confirmBlockers", String(decision.blocks.length), "resolve")}
                  disabled={decision.confirm.disabled}
                  onClick={decision.confirm.press}
                  className={cornerButtonClass("resolve", "primary", decision.confirm.disabled)}
                >
                  <CornerLabel>{decision.confirm.label}</CornerLabel>
                </button>
                <div className="corner-action-secondary">
                  {plainButton("resetBlocks", decision.clear, "secondary")}
                </div>
              </>
            ) : (
              <>{noneButton(decision.none, "blockNone")}</>
            )}
          </>
        )}

        {(decision.type === "priority" || decision.type === "waiting") && (
          <>
            {decision.type === "priority" && decision.offers.length > 0 && (
              <div className="corner-action-offers">{decision.offers.map(offerButton)}</div>
            )}
            {/* Waiting offers no action: when priority arrives the button counts as a new offer, so a press made while Waiting still shows is dropped. */}
            {decision.type === "priority" ? passButton(decision) : (
              <button {...corner("main", "idle", "idle", "dim")}
                disabled
                className={cornerButtonClass("secondary", "primary", true, attentionClass)}
              >
                <CornerLabel>{decision.label}</CornerLabel>
              </button>
            )}
            <div className="corner-action-secondary">
              {decision.turn && (decision.turn.action === "endTurn" ? endTurnButton(decision.turn) : stopPassingButton(decision.turn))}
              {decision.resolveAll && resolveAllButton(decision.resolveAll)}
              {decision.type === "priority" && decision.passing && passingBesidePass(decision.passing, decision.window)}
            </div>
          </>
        )}

        {/* Nothing to answer: a note where the main button was, and the stop beneath it. */}
        {decision.type === "passing" && (
          <>
            {decision.request.type === "run" ? cancelRunButton(decision.request.stop, "primary") : passingNote(decision.request.label, "main")}
            {decision.request.type === "turn" && decision.request.stop && (
              <div className="corner-action-secondary">{stopPassingButton(decision.request.stop)}</div>
            )}
          </>
        )}
      </div>

      {decision.type === "block" && decision.pendingBlocker !== null && (
        <div className="absolute bottom-full right-0 mb-3 whitespace-nowrap rounded-[8px] border border-cyan-300/25 bg-cyan-950/95 px-4 py-2 text-sm font-medium text-cyan-100 shadow-lg">
          {t("actionButton.selectAttackerForBlocker")}
        </div>
      )}

      {decision.type === "attack" && decision.picker && (
        <AttackTargetPicker
          validTargets={decision.picker.validTargets}
          validTargetsByAttacker={decision.picker.validTargetsByAttacker}
          selectedAttackers={decision.attackers}
          requests={decision.picker.requests}
          openerRef={confirmAttackersRef}
          onConfirm={decision.picker.confirm}
          onCancel={decision.picker.cancel}
        />
      )}
    </>
  );
}
