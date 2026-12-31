import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import type { AttackTarget, ManaCost, ObjectId, PassDestination, WaitingFor } from "../../adapter/types.ts";
import { useLastLifeWarning } from "../../hooks/useLastLifeWarning.ts";
import { usePlayerId } from "../../hooks/usePlayerId.ts";
import { useStateDisplay } from "../../hooks/useStateDisplay.ts";
import { useGameStore } from "../../stores/gameStore.ts";
import { useMultiplayerStore } from "../../stores/multiplayerStore.ts";
import { blockerAssignmentPairs, useUiStore } from "../../stores/uiStore.ts";
import {
  aimedAttacks,
  type AttackAssignments,
  buildAttacks,
  getValidAttackTargets,
  getValidAttackTargetsByAttacker,
  hasMultipleAttackTargets,
} from "../../utils/combat.ts";
import { isOpponentsStackTop } from "../../viewmodel/gameStateView.ts";
import { isPassWithheld } from "../../viewmodel/passAdmission.ts";
import { offeredAttackers } from "../board/offeredAttackers.ts";
import {
  applyBlockClick,
  canSubmitBlockDraft,
  declarationKey,
  useBindBlockOffer,
  useBlockDraft,
} from "../choiceDraft.ts";
import { dispatchAction, dispatchResolveAll } from "../dispatch.ts";
import { dispatchPassTurn } from "../passTurnRequest.ts";
import { type DecisionButton, decisionButton } from "./decisionButton.ts";
import { useSoleOwner } from "./soleOwner.ts";

/** Declaring nothing takes two presses: the first changes the label, for a moment. */
export interface TwoPressButton extends DecisionButton {
  stage: "ask" | "confirm";
}

/** The player asked to confirm an attack whose targets are still open: what `AttackTargetPicker` needs. */
export interface AttackTargetRequest {
  /** How often it was asked for since it last closed. Asking again brings back a dialog that was moved aside. */
  requests: number;
  validTargets: AttackTarget[];
  validTargetsByAttacker: Record<string, AttackTarget[]> | undefined;
  confirm: (attacks: [ObjectId, AttackTarget][]) => void;
  cancel: () => void;
}

export interface AttackDecision {
  type: "attack";
  /** The selected attackers. */
  attackers: ObjectId[];
  /** Holds for every button here: an answer is on its way. */
  disabled: boolean;
  confirmLabel: string;
  /**
   * Declares the selected attackers. With `assignments` each goes to its target there; nothing is
   * sent while one of them has none. Without, each goes to its only target, and where there are more
   * `picker` asks for them.
   */
  confirm: (assignments?: AttackAssignments) => void;
  clear: DecisionButton;
  none: TwoPressButton;
  all: DecisionButton;
  picker: AttackTargetRequest | null;
}

export interface BlockDecision {
  type: "block";
  /** The staged blocks, as `[blocker, attacker]`. */
  blocks: [ObjectId, ObjectId][];
  /** The blocker picked last, for which an attacker is to be clicked. */
  pendingBlocker: ObjectId | null;
  confirm: DecisionButton;
  clear: DecisionButton;
  none: TwoPressButton;
}

/** A request to keep passing, while it runs. */
export type PassingRequest =
  /** Through the stack. The label of `stop` says what is happening. */
  | { type: "run"; stop: DecisionButton }
  /** To the end of a turn. `stop` is `null` where the request isn't this player's to take back. */
  | { type: "turn"; label: string; stop: DecisionButton | null };

/** End turn (Pass All on another player's turn), or in its place the button that takes back a Pass turn held for this response. */
export interface TurnButton extends DecisionButton {
  action: "endTurn" | "stopPassing";
}

/** An action the engine offers beside the pass. */
export interface OfferButton extends DecisionButton {
  id: string;
  cost: ManaCost | null;
  /** What the offer costs beyond `cost` (`useLastLifeWarning`). */
  warning?: string;
}

export interface PriorityDecision {
  type: "priority";
  window: "stack" | "empty";
  /** `leadsTo` is what the label says: `Unknown` for a plain Pass Priority. */
  pass: DecisionButton & { leadsTo: PassDestination };
  turn: TurnButton | null;
  resolveAll: DecisionButton | null;
  passing: PassingRequest | null;
  offers: OfferButton[];
}

/** Nothing to answer while the game passes for the player. */
export interface PassingDecision {
  type: "passing";
  request: PassingRequest;
}

/** Another player's answer, or a dialog's. */
export interface WaitingDecision {
  type: "waiting";
  label: string;
  turn: TurnButton | null;
  resolveAll: DecisionButton | null;
}

export type ActionDecision =
  | AttackDecision
  | BlockDecision
  | PriorityDecision
  | PassingDecision
  | WaitingDecision;

type ActionMode =
  | "combat-attackers"
  | "combat-blockers"
  | "priority-stack"
  | "priority-empty"
  | "hidden";

function actionMode(
  waitingFor: WaitingFor | null | undefined,
  stackLength: number,
  canAct: boolean,
): ActionMode {
  if (!waitingFor || !canAct) return "hidden";

  if (waitingFor.type === "DeclareAttackers") {
    return "combat-attackers";
  }
  if (waitingFor.type === "DeclareBlockers") {
    return "combat-blockers";
  }
  if (waitingFor.type === "Priority") {
    return stackLength > 0 ? "priority-stack" : "priority-empty";
  }

  return "hidden";
}

/** The declaration whose attackers or blocks `uiStore` holds; `null` while no view asks for one. */
let selectionFor: "attackers" | "blockers" | null = null;

/**
 * The main decision of the moment: attack, block, pass priority, or wait; with the labels and what
 * each button does. The view only draws it.
 *
 * MOUNT IT ONCE. It also sets `uiStore`'s combat mode, handles the clicks on blockers and binds the
 * block offer, and clears the selection when the declaration is over. A second one at the same time
 * throws in development. A view may take another's place in one commit: the selection stays while
 * the declaration does. (Not under React's StrictMode, see `useSoleOwner`.)
 */
export function useActionDecision(): ActionDecision {
  const { t } = useTranslation("game");
  const lastLifeWarning = useLastLifeWarning();
  const takenOver = useSoleOwner("useActionDecision");
  const playerId = usePlayerId();
  const stateDisplay = useStateDisplay();
  const { offer, assignments: blockerAssignments, canAct: canActForWaitingState } = useBlockDraft();
  const gameState = useGameStore((s) => s.gameState);
  const waitingFor = useGameStore((s) => s.waitingFor);
  const stackLength = useGameStore((s) => s.gameState?.stack.length ?? 0);
  const opponentsObjectOnTop = useGameStore((s) => isOpponentsStackTop(s.gameState, playerId));
  // CR 724.5: the engine names the seats whose turn-boundary request this
  // viewer's CancelAutoPass would withdraw (null while no interaction is
  // published). The viewer's own `auto_pass` entry cannot say: a controlled seat
  // keeps an entry it cannot cancel, and a controller holds none for the seat
  // it controls.
  const cancelSeatCount = useGameStore((s) => s.viewerInteraction
    ? (s.viewerInteraction.passTurnCancelSeats?.length ?? 0)
    : null);
  // A Pass turn the engine holds for a response is a live priority window: the
  // real row stays, with Stop passing in it (PassPriority keeps the armed
  // request).
  const heldForResponse = useGameStore((s) => s.viewerInteraction?.passTurnResponseTo != null);

  const selectedAttackers = useUiStore((s) => s.selectedAttackers);
  const selectAllAttackers = useUiStore((s) => s.selectAllAttackers);
  const clearCombatSelection = useUiStore((s) => s.clearCombatSelection);
  const setCombatMode = useUiStore((s) => s.setCombatMode);
  const setCombatClickHandler = useUiStore((s) => s.setCombatClickHandler);
  const pendingBlocker = useUiStore((s) => (offer ? s.pendingBlocker : null));
  const setPendingBlocker = useUiStore((s) => s.setPendingBlocker);

  const blockerPairs = useMemo(
    () => blockerAssignmentPairs(blockerAssignments),
    [blockerAssignments],
  );

  const canCompanionToHand = useGameStore((s) =>
    s.legalActions.some((a) => a.type === "CompanionToHand"),
  );

  // CR 116.2c: this ordered offer list is projected by the engine. Each action
  // already carries its engine-authored display name and cost, so the frontend
  // renders and dispatches it unchanged.
  const endContinuousEffectOffers = useGameStore(
    (s) => s.endContinuousEffectOffers,
  );

  // CR 117.4: the engine names where this pass leads; the client only formats
  // it, as the step the press goes to. Absent or `Unknown` reads as a plain pass. A pass the engine does
  // not offer disables the pass control. The secondary's `SetAutoPass` has its
  // own engine-published refusal.
  const destination = useGameStore((s) => s.gameState?.derived?.pass_destination);
  // CR 117.1 + CR 117.4: the engine publishes when the viewer's own Resolve
  // All run waits on their explicit pass at this window. It only decides that
  // Resolve is shown; `passWithheld` still decides whether it can be pressed.
  const stackRunPause = useGameStore((s) => s.gameState?.derived?.stack_run_pause);
  const passWithheld = useGameStore(isPassWithheld);
  const autoPassRefused = useGameStore((s) => s.gameState?.derived?.auto_pass_refusal != null);

  const mode = actionMode(waitingFor, stackLength, canActForWaitingState);

  // Skip-confirm state for No Attacks / No Blocks
  const [skipArmed, setSkipArmed] = useState<"attackers" | "blockers" | null>(null);
  const skipTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  // Attack target picker (multiplayer): how often it was asked for since it last closed, 0 while
  // it is closed. Asking again brings back a dialog that the player moved aside.
  const [targetPickerRequests, setTargetPickerRequests] = useState(0);
  // With no attacker left to aim it closes: brought back, it would offer to declare none, and
  // attackers selected later would open it by themselves.
  if (targetPickerRequests > 0 && selectedAttackers.length === 0) setTargetPickerRequests(0);
  const isMultiTarget = hasMultipleAttackTargets(gameState);
  const validAttackTargets = getValidAttackTargets(gameState);
  const validAttackTargetsByAttacker = getValidAttackTargetsByAttacker(gameState);

  // A chosen creature the engine no longer lists as a possible attacker leaves the selection: one that
  // left with a conceding owner (CR 800.4a) could otherwise be neither aimed nor deselected. The others
  // keep their targets.
  const offered = useMemo(() => offeredAttackers(gameState, waitingFor, playerId), [gameState, playerId, waitingFor]);
  const listedAttackers = mode === "combat-attackers" ? offered : null;
  useLayoutEffect(() => {
    if (!listedAttackers) return;
    const { selectedAttackers: selected, selectAllAttackers } = useUiStore.getState();
    const listed = selected.filter((id) => listedAttackers.includes(id));
    if (listed.length < selected.length) selectAllAttackers(listed);
  }, [listedAttackers]);

  // Reset skip-confirm when mode changes, or when the declaration decision it was armed
  // on is replaced (a restored, re-minted, or handed-off attacker/blocker prompt keeps the
  // mode but is a new decision, so the first tap must not carry over to it).
  const gameSessionGeneration = useGameStore((s) => s.gameSessionGeneration);
  const viewerInteraction = useGameStore((s) => s.viewerInteraction);
  const rewindCount = useGameStore((s) => s.rewindCount);
  const attackOfferKey = useMemo(
    () => (waitingFor?.type === "DeclareAttackers"
      ? declarationKey(waitingFor, gameSessionGeneration, viewerInteraction, rewindCount)
      : null),
    [waitingFor, gameSessionGeneration, viewerInteraction, rewindCount],
  );
  const blockOfferKey = offer?.key ?? null;
  useEffect(() => {
    setSkipArmed(null);
    if (skipTimerRef.current) {
      clearTimeout(skipTimerRef.current);
      skipTimerRef.current = null;
    }
  }, [mode, blockOfferKey, attackOfferKey]);

  // Set combat mode and register click handlers
  useEffect(() => {
    const declaration = mode === "combat-attackers" ? "attackers" : mode === "combat-blockers" ? "blockers" : null;
    // Left by a view whose place this one took in the commit that also ended the declaration.
    if (selectionFor !== null && selectionFor !== declaration) clearCombatSelection();
    selectionFor = declaration;
    if (declaration !== null) setCombatMode(declaration);
    return () => {
      // The view that took this one's place is mounted by now and goes on with the selection.
      if (declaration === null || takenOver()) return;
      selectionFor = null;
      clearCombatSelection();
    };
  }, [mode, setCombatMode, clearCombatSelection, takenOver]);

  // The offer binding owns the whole blocker draft lifecycle, the picked blocker
  // included: a different decision (another prompt, acting seat, engine
  // interaction id or rewind) starts empty, while an equal re-issue of the same
  // decision keeps the picked blocker and every staged edge.
  useBindBlockOffer(canActForWaitingState);

  // Blocker click handler
  const handleBlockerClick = useCallback(
    (objectId: ObjectId) => {
      // Selecting a blocker never clears its other assignments: one blocker can
      // be assigned to multiple attackers. A second click on an attacker toggles
      // only that pair, and only where the engine's rooms for the blocker allow
      // it (a removal never needs room). Without a live offer (the seat cannot
      // act, or an undo is pending) a click stages nothing.
      applyBlockClick(offer, objectId);
    },
    [offer],
  );

  useEffect(() => {
    if (mode === "combat-blockers") {
      setCombatClickHandler(handleBlockerClick);
    }
    return () => {
      if (mode === "combat-blockers") {
        setCombatClickHandler(null);
      }
    };
  }, [mode, handleBlockerClick, setCombatClickHandler]);

  // Reset pending blocker on mode change
  useEffect(() => {
    setPendingBlocker(null);
  }, [mode, setPendingBlocker]);

  const actionBlocked = useMultiplayerStore((s) => s.actionPending);

  // -- Handlers --

  function handleSkipConfirm(skipType: "attackers" | "blockers") {
    if (skipArmed === skipType) {
      // Second tap: dispatch
      if (skipTimerRef.current) {
        clearTimeout(skipTimerRef.current);
        skipTimerRef.current = null;
      }
      setSkipArmed(null);
      if (skipType === "attackers") {
        dispatchAction({ type: "DeclareAttackers", data: { attacks: [] } });
      } else {
        dispatchAction({ type: "DeclareBlockers", data: { assignments: [] } });
      }
    } else {
      // First tap: arm
      setSkipArmed(skipType);
      skipTimerRef.current = setTimeout(() => {
        setSkipArmed(null);
        skipTimerRef.current = null;
      }, 1200);
    }
  }

  function declareAttackers(attacks: [ObjectId, AttackTarget][]) {
    dispatchAction({ type: "DeclareAttackers", data: { attacks } });
  }

  function handleConfirmAttackers(assignments?: AttackAssignments) {
    if (assignments !== undefined) {
      const aimed = aimedAttacks(selectedAttackers, assignments);
      if (aimed != null) declareAttackers(aimed);
      return;
    }
    if (isMultiTarget) {
      setTargetPickerRequests((requests) => requests + 1);
      return;
    }
    const attacks = buildAttacks(
      selectedAttackers,
      validAttackTargetsByAttacker,
      validAttackTargets,
    );
    if (attacks == null) {
      // A present support map can authoritatively give a selected candidate no
      // selectable targets. Keep the complete selection in the picker rather
      // than silently sending a shortened declaration; only the engine decides
      // whether an eventual full declaration is accepted.
      setTargetPickerRequests((requests) => requests + 1);
      return;
    }
    declareAttackers(attacks);
  }

  function handleTargetPickerConfirm(attacks: [ObjectId, AttackTarget][]) {
    setTargetPickerRequests(0);
    declareAttackers(attacks);
  }

  function handleConfirmBlockers() {
    if (!canSubmitBlockDraft(offer, blockerAssignments)) return;
    dispatchAction({
      type: "DeclareBlockers",
      data: { assignments: blockerPairs },
    });
  }

  function handleClearAttackers() {
    clearCombatSelection();
    setCombatMode("attackers");
  }

  function handleClearBlockers() {
    // Drop the staged edges only: the bound offer and the click handler stay.
    useUiStore.setState({ blockerAssignments: new Map(), pendingBlocker: null });
  }

  const button = (label: string, press: () => void) => decisionButton(label, press, actionBlocked);
  // What runs can be stopped at any time, also while an answer is on its way.
  const cancelAutoPass = (label: string) =>
    decisionButton(label, () => void dispatchAction({ type: "CancelAutoPass" }).catch(() => undefined), false);

  if (mode === "combat-attackers") {
    const armed = skipArmed === "attackers";
    return {
      type: "attack",
      attackers: selectedAttackers,
      disabled: actionBlocked,
      confirmLabel: t("actionButton.confirmAttackers", { count: selectedAttackers.length }),
      confirm: handleConfirmAttackers,
      clear: button(t("actionButton.clearAttackers"), handleClearAttackers),
      none: {
        ...button(
          t(armed ? "actionButton.attackWithNoneConfirm" : "actionButton.attackWithNone"),
          () => handleSkipConfirm("attackers"),
        ),
        stage: armed ? "confirm" : "ask",
      },
      all: button(t("actionButton.attackWithAll"), () => selectAllAttackers([...offered])),
      picker: targetPickerRequests > 0 ? {
        requests: targetPickerRequests,
        validTargets: validAttackTargets,
        validTargetsByAttacker: validAttackTargetsByAttacker,
        confirm: handleTargetPickerConfirm,
        cancel: () => setTargetPickerRequests(0),
      } : null,
    };
  }

  if (mode === "combat-blockers") {
    const armed = skipArmed === "blockers";
    return {
      type: "block",
      blocks: blockerPairs,
      pendingBlocker,
      confirm: button(t("actionButton.confirmBlockers", { count: blockerPairs.length }), handleConfirmBlockers),
      clear: button(t("actionButton.resetBlocks"), handleClearBlockers),
      none: {
        ...button(
          t(armed ? "actionButton.blockWithNoneConfirm" : "actionButton.blockWithNone"),
          () => handleSkipConfirm("blockers"),
        ),
        stage: armed ? "confirm" : "ask",
      },
    };
  }

  // The one displayed decision model classifies the armed auto-pass. A
  // committed human authorization is visible and revocable; the AI's internal
  // recheck session is a decision policy, not a human-owned UI state, and
  // reads as no auto-pass.
  // A Pass turn the engine holds for a response is classified as an ordinary
  // priority window by the shared projection (`passTurnResponseTo`), so it
  // arrives here as no auto-pass and draws the real priority row, whose Stop
  // passing cancels it (PassPriority keeps the armed request).
  const isEndingTurn = stateDisplay.autoPass === "turnBoundary" || stateDisplay.autoPass === "myNextTurn";
  const isResolvingStack = stateDisplay.autoPass === "stackResolving";
  // A stack window offers Resolve, and, during the viewer's own run, only when
  // the engine says that run waits on the viewer's pass; the run's cancel
  // stays beside it.
  const showsStackResolve =
    (mode === "priority-stack" && !isResolvingStack) || stackRunPause != null;
  // The cancel control follows the engine's answer; a viewer it cannot cancel
  // for (the controlled seat) keeps the status as a plain note, not a button.
  // Without a published interaction the viewer's own request decides, as before.
  const turnCancelOffered = cancelSeatCount === null ? isEndingTurn : cancelSeatCount > 0 && !heldForResponse;

  const idle = mode === "hidden" && !isEndingTurn;
  const showIdle = idle && !isResolvingStack && !showsStackResolve && !turnCancelOffered;
  const showStackPanel = showsStackResolve || (showIdle && stackLength > 0);
  const showEmptyPanel =
    (mode === "priority-empty" && !isEndingTurn && !isResolvingStack) || (showIdle && !showStackPanel);

  const passing: PassingRequest | null = isResolvingStack
    ? { type: "run", stop: cancelAutoPass(t("actionButton.resolvingStack")) }
    : turnCancelOffered || isEndingTurn
      ? {
          type: "turn",
          label: t("actionButton.passing"),
          stop: turnCancelOffered ? cancelAutoPass(t("actionButton.stopPassing")) : null,
        }
      : null;
  // Nothing to answer: only the request, and its stop.
  if (!showStackPanel && !showEmptyPanel && passing !== null) return { type: "passing", request: passing };

  // While a Pass turn is held for a response the row stays an ordinary priority
  // window; its stop cancels the armed request (Enter does the same).
  // Otherwise the request ends when the current turn does, whoever's turn it is; a turn that is not yours is not yours to
  // end, so there it reads Pass All.
  const otherTurn = stateDisplay.turn === "theirs" || stateDisplay.turn === "none";
  const turn: TurnButton | null = showStackPanel && heldForResponse
    ? (cancelSeatCount ?? 0) > 0
      ? { ...cancelAutoPass(t("actionButton.stopPassing")), action: "stopPassing" }
      : null
    : isEndingTurn
      ? null
      : {
          ...decisionButton(
            t(otherTurn ? "actionButton.passAll" : "actionButton.endTurn"), () => void dispatchPassTurn(), idle || actionBlocked || autoPassRefused,
          ),
          action: "endTurn",
        };
  const resolveAll = showStackPanel && !isResolvingStack
    ? decisionButton(
        t("actionButton.resolveAll"), () => void dispatchResolveAll(playerId), showIdle || actionBlocked,
      )
    : null;
  if (showIdle) return { type: "waiting", label: t("playerLatency.waiting"), turn, resolveAll };

  // On a turn that is not this side's the label names the submitted action, Pass Priority,
  // even when the published destination is a resolution or a step change: once all players
  // pass in succession the top of the stack resolves or, if the stack is empty, the step
  // ends, on any player's turn (CR 117.4). Whose turn it is comes from
  // the engine's published owner (a shared team's turn is every member's, CR 805.4a;
  // a controlled seat's turn is the controller's to play, CR 724.5). With no published
  // owner view the engine's destination still reads as published. One window differs: while an opponent's spell
  // or ability is the next to resolve, the button says Resolve, so that it does not look like an empty window.
  const leadsTo: PassDestination = showStackPanel && (!otherTurn || opponentsObjectOnTop)
    ? { type: "Resolve" }
    : !otherTurn && (destination?.type === "Step" || destination?.type === "NextTurn")
      ? destination
      : { type: "Unknown" };

  const offers: OfferButton[] = idle || isResolvingStack ? [] : [
    ...(canCompanionToHand ? [{
      ...button(t("actionButton.companionToHand"), () => dispatchAction({ type: "CompanionToHand" })),
      id: "companion",
      cost: null,
      warning: lastLifeWarning({ type: "CompanionToHand" }),
    }] : []),
    // CR 116.2c: pay a continuous effect's printed termination cost.
    // The engine offers this at any priority window while the effect lives and the cost is payable.
    ...endContinuousEffectOffers.map((endEffect) => ({
      ...button(
        t("actionButton.endContinuousEffect", { source: endEffect.data.source_name }),
        () => dispatchAction(endEffect),
      ),
      id: String(endEffect.data.group),
      cost: endEffect.data.cost,
      warning: lastLifeWarning(endEffect),
    })),
  ];

  return {
    type: "priority",
    window: showStackPanel ? "stack" : "empty",
    pass: {
      ...decisionButton(
        passLabel(leadsTo), () => dispatchAction({ type: "PassPriority" }), actionBlocked || passWithheld,
      ),
      leadsTo,
    },
    turn,
    resolveAll,
    passing,
    offers,
  };

  function passLabel(to: PassDestination): string {
    switch (to.type) {
      case "Resolve":
        return t("actionButton.resolve");
      case "Step":
        return t(`advance.goTo.${to.data}`);
      case "NextTurn":
        return t("advance.toNextTurn");
      case "Unknown":
        return t("advance.passPriority");
    }
  }
}
