import { useCallback, useMemo } from "react";

import type { GameAction, ObjectId } from "../../adapter/types.ts";
import { useBoardInteractionState } from "../../components/board/BoardInteractionContext.tsx";
import { useIsMobile } from "../../hooks/useIsMobile.ts";
import { useGameStore } from "../../stores/gameStore.ts";
import { hoverOwner, useUiStore } from "../../stores/uiStore.ts";
import { collectObjectActions, resolveObjectActivation } from "../../viewmodel/cardActionChoice.ts";
import {
  boardChoiceMaxSelection,
  buildBoardChoiceAction,
  getBoardChoiceView,
  isBoardChoiceImmediate,
  type BoardChoiceView,
} from "../../viewmodel/gameStateView.ts";
import { canPickBlocker, canToggleBlock, useBlockDraft, type BlockDraft } from "../choiceDraft.ts";
import { dispatchAction, isActionPending } from "../dispatch.ts";

/** What a click on a permanent is for right now. */
export type PermanentUse = "choose" | "attack" | "block" | "target" | "use" | "untap";

/** The press behind a click. A React mouse event is one. */
export interface PermanentPress {
  clientX: number;
  clientY: number;
  stopPropagation(): void;
  /** What pressed, from a view that follows it (`useClickPointerType`). */
  pointerType?: string;
}

export interface PermanentActivationOptions {
  /** The pile this permanent stands for: the click acts through the permanent
   *  itself or, where that one can't be used, the first member that can. */
  pileIds?: readonly ObjectId[];
  /** Answers the click in place of the permanent: a pile that asks for its members. */
  onPrimaryClickOverride?: () => void;
  /** Takes over the attack step, which otherwise adds the creature to
   *  `selectedAttackers` or takes it out. Called only with possible attackers. */
  onAttack?: (objectId: ObjectId) => void;
  /** What a further click on the pile does while the engine is still at work on the
   *  last one: it asks the same of the same member, which counts once, or, where it
   *  is for mana, it goes on with the next member. */
  nextClick?: "sameMember" | "nextMember";
}

export interface PermanentActivation {
  /** The click. Without a press the debug menu opens in the corner. */
  activate(press?: PermanentPress): void;
  /** What the click would do. Null when it only looks: it opens the attachments,
   *  selects the permanent, or does nothing while a prompt asks for others. */
  can: PermanentUse | null;
  /** The permanent the click acts through: itself, or a member of its pile. */
  actsThrough: ObjectId;
  /** The choice on the board that this permanent itself is a candidate of. */
  boardChoice: BoardChoiceView | null;
  /** One of its attachments can be chosen, so a click that only looks shows them. */
  attachmentsActionable: boolean;
  showAttachmentFan(): void;
  /** What the click was decided from, for a card that also draws it. */
  blockDraft: BlockDraft;
  isMobile: boolean;
}

/** One step of the click: what it is for, and what it does. */
interface ClickStep {
  use: PermanentUse | null;
  run(press?: PermanentPress): void;
  /** What it sends to the engine, where that is a tap for mana or takes one back.
   *  Asked at the click: the board that was drawn can be older. */
  mana?: () => GameAction | null;
}

const NOTHING: ClickStep = { use: null, run: () => {} };

/** What a click on a permanent does. Reads the enclosing `BoardInteractionContext`. */
export function usePermanentActivation(
  objectId: ObjectId,
  { pileIds, onPrimaryClickOverride, onAttack, nextClick = "sameMember" }: PermanentActivationOptions = {},
): PermanentActivation {
  const {
    activatableObjectIds,
    boardChoiceObjectIds,
    manaTappableObjectIds,
    selectableManaCostCreatureIds,
    undoableTapObjectIds,
    validAttackerIds,
    validTargetObjectIds,
  } = useBoardInteractionState();
  const isMobile = useIsMobile();
  const waitingFor = useGameStore((s) => s.waitingFor);
  const gameObjects = useGameStore((s) => s.gameState?.objects);
  const blockDraft = useBlockDraft();
  const { offer: blockOffer, assignments: blockerAssignments, canAct: canActForWaitingState } = blockDraft;
  const pendingBlocker = useUiStore((s) => s.pendingBlocker);
  const combatMode = useUiStore((s) => s.combatMode);
  const combatClickHandler = useUiStore((s) => s.combatClickHandler);
  const selectedCardIds = useUiStore((s) => s.selectedCardIds);
  const boardChoice = useMemo(() => {
    const choice = getBoardChoiceView(waitingFor, gameObjects);
    return canActForWaitingState ? choice : null;
  }, [canActForWaitingState, gameObjects, waitingFor]);
  // The prompt authority may authorize a different viewer from its named seat.
  const tapCreatureCostChoice = canActForWaitingState
    && waitingFor?.type === "PayCost"
    && waitingFor.data.kind.type === "TapCreatures"
    ? waitingFor.data
    : null;
  const equipTargetChoice = canActForWaitingState && waitingFor?.type === "EquipTarget"
    ? waitingFor.data
    : null;
  // The viewer-scoped engine projection owns both the attachment relationship
  // and whether one is actionable for this interaction. The board must not
  // rediscover either fact from the raw snapshot. "Actionable" is per card:
  // the projection lists every attachment and marks the ones it published a
  // pick for, so this asks whether ANY of them carries one.
  const attachmentsActionable = useGameStore(
    (s) => s.viewerInteraction?.attachmentViews[objectId]?.cards.some((card) => card.submission !== null) ?? false,
  );

  const showAttachmentFan = useCallback(() => {
    const { dismissPreview, setAttachmentFanHost } = useUiStore.getState();
    dismissPreview();
    setAttachmentFanHost(objectId);
  }, [objectId]);

  const verdictOn = (id: ObjectId) => {
    // THE single authority for "what does a click on this bucket do"
    // (viewmodel/cardActionChoice.ts). Owns the CR 605.1a mana/non-mana
    // partition and the #506 confirmation gate; this site never re-derives it.
    const store = useGameStore.getState();
    return resolveObjectActivation(
      collectObjectActions(store.legalActionsByObject, id),
      store.gameState?.objects[id],
      { activatableObjectIds, manaTappableObjectIds },
      id,
    );
  };

  const activateObject = (id: ObjectId) => {
    const verdict = verdictOn(id);
    switch (verdict.kind) {
      case "dispatch":
        dispatchAction(verdict.action);
        return;
      case "choose":
        useUiStore.getState().setPendingAbilityChoice({ objectId: id, actions: verdict.actions });
        return;
      case "none":
        // Reachable only through the render→click staleness window: the ring
        // was painted from a bucket this click no longer sees. Doing nothing
        // is correct — and, as before, this branch does NOT fall through to
        // select/inspect, because the chain already committed to it.
        return;
      default: {
        // CLAUDE.md "exhaustive match without wildcard fallbacks": a new
        // ObjectActivation variant is a compile error here, never a silent drop.
        const _exhaustive: never = verdict;
        return _exhaustive;
      }
    }
  };

  const look = (press?: PermanentPress) => {
    const { inspectObjectSticky, selectedObjectId, selectObject } = useUiStore.getState();
    const attachments = useGameStore.getState().gameState?.objects[objectId]?.attachments ?? [];
    if (attachmentsActionable) {
      // The host is not a legal choice, but one of its attachments is. Open
      // the full-card chooser rather than requiring a precise click on an
      // overlapping attachment peek. The fan derives every selectable card
      // from the engine's current legal-target set.
      //
      // Placed after the host's own target / activation / undo intent for the
      // same reason the affordance-set branch below is placed last: the premise
      // "the host is not a legal choice" is not something this branch can see.
      // During Priority `HumanResponseModel::ExactCandidates` publishes a fan for
      // EVERY activatable attachment, so the fan's existence says nothing about
      // the host — and while this sat above the host's ability, a creature with its
      // own ability was unreachable whenever an Aura or Equipment on it was also
      // activatable. The fan cannot stand in for the host either: it excludes the
      // host by design (`AttachmentFan.tsx`, `id !== host.id`), so the host's
      // ability had no path at all. Reported for Slumbering Keepguard under
      // Cooped Up, whose `{2}{W}` is legitimately activatable from the
      // battlefield — no engine defect required.
      showAttachmentFan();
    } else if (attachments.some((id) => activatableObjectIds.has(id) || manaTappableObjectIds.has(id))) {
      // The host offers nothing, but an attached Aura/Equipment/Fortification does
      // (CR 301.5 / CR 303.4 — it is its own object). Its only in-place affordance is
      // a ~22px peek deliberately rendered BELOW the host (attachmentPeekPx, zIndex
      // 5 - i), under the 44px touch-target floor. Fall through to the full-card
      // chooser. Same affordance sets the host's own ring uses, so this can never
      // offer what the board would not; placed LAST so it can never pre-empt the
      // host's target / activation / undo intent.
      //
      // Selection is set UNCONDITIONALLY, deliberately unlike the plain-click
      // fallback below which TOGGLES. This branch always opens the fan, so a
      // toggle would strand the fan open over a host that just lost its white
      // ring, its attachment expansion and its exile-link expansion.
      selectObject(objectId);
      showAttachmentFan();
    } else if (isMobile) {
      inspectObjectSticky(objectId, undefined, undefined, undefined, undefined, hoverOwner(objectId), press?.pointerType);
    } else {
      selectObject(selectedObjectId === objectId ? null : objectId);
    }
  };

  // The one place that orders what a click can be for.
  //
  // A permanent and its attachments are each independently clickable in place
  // — the host by its face, an attached Equipment/Aura by its right-edge peek
  // (CR 301.5 / 303.4: an attachment is its own legal object). We deliberately
  // do NOT hijack an ambiguous click into the AttachmentFan here: direct
  // targeting must always work. When the peek is an awkward click target the
  // player can open the fan explicitly via the attachment badge instead of being
  // forced through it.
  const clickStep = (id: ObjectId): ClickStep => {
    // A PayCost TapCreatures prompt is mid-cost resolution — check before combat
    // mode so clicks land even when DeclareAttackers combat mode is active.
    if (boardChoice && boardChoiceObjectIds.has(id)) {
      if (isBoardChoiceImmediate(boardChoice)) {
        return { use: "choose", run: () => dispatchAction(buildBoardChoiceAction(boardChoice, [id])) };
      }
      const maxSelection = boardChoiceMaxSelection(boardChoice);
      const picked = selectedCardIds.filter((selected) => boardChoice.objectIds.includes(selected));
      return selectedCardIds.includes(id) || maxSelection == null || picked.length < maxSelection
        ? { use: "choose", run: () => useUiStore.getState().toggleSelectedCard(id) }
        : NOTHING;
    }
    if (tapCreatureCostChoice && selectableManaCostCreatureIds.has(id)) {
      return selectedCardIds.includes(id) || selectedCardIds.length < tapCreatureCostChoice.count
        ? { use: "choose", run: () => useUiStore.getState().toggleSelectedCard(id) }
        : NOTHING;
    }
    if (combatMode === "attackers" && waitingFor?.type === "DeclareAttackers") {
      return validAttackerIds.has(id)
        ? { use: "attack", run: () => (onAttack ?? useUiStore.getState().toggleAttacker)(id) }
        : NOTHING;
    }
    if (combatMode === "blockers" && waitingFor?.type === "DeclareBlockers" && combatClickHandler) {
      const editable = canPickBlocker(blockOffer, blockerAssignments, id)
        || (pendingBlocker !== null && canToggleBlock(blockOffer, blockerAssignments, pendingBlocker, id));
      return { use: editable ? "block" : null, run: () => combatClickHandler(id) };
    }
    if (equipTargetChoice?.valid_targets.includes(id)) {
      const { equipment_id } = equipTargetChoice;
      return {
        use: "target",
        run: () => dispatchAction({ type: "Equip", data: { equipment_id, target_id: id } }),
      };
    }
    if (validTargetObjectIds.has(id)) {
      return {
        use: "target",
        run: () => dispatchAction({ type: "ChooseTarget", data: { target: { Object: id } } }),
      };
    }
    if (activatableObjectIds.has(id) || manaTappableObjectIds.has(id)) {
      return {
        use: "use",
        run: () => activateObject(id),
        mana: () => {
          if (activatableObjectIds.has(id)) return null;
          const verdict = verdictOn(id);
          return verdict.kind === "dispatch" ? verdict.action : null;
        },
      };
    }
    if (undoableTapObjectIds.has(id)) {
      const action: GameAction = { type: "UntapLandForMana", data: { object_id: id } };
      return { use: "untap", run: () => dispatchAction(action), mana: () => action };
    }
    return { use: null, run: look };
  };

  const own = clickStep(objectId);
  const actsThrough = own.use === null
    ? pileIds?.find((id) => clickStep(id).use !== null) ?? objectId
    : objectId;
  const step = actsThrough === objectId ? own : clickStep(actsThrough);

  const isPending = ({ mana }: ClickStep) => {
    const action = mana?.() ?? null;
    return action !== null && isActionPending(action);
  };
  /** The step at the moment of the click. Null while the engine has every member's still to do. */
  const stepNow = (): ClickStep | null => {
    if (nextClick === "sameMember" || !isPending(step)) return step;
    return pileIds?.map(clickStep).find((other) => other.use === step.use && !isPending(other)) ?? null;
  };

  const activate = (press?: PermanentPress) => {
    const { debugInteractionMode, openDebugContextMenu } = useUiStore.getState();
    if (debugInteractionMode) {
      press?.stopPropagation();
      openDebugContextMenu({ objectId, x: press?.clientX ?? 0, y: press?.clientY ?? 0, surface: "game" });
      return;
    }
    if (onPrimaryClickOverride) {
      press?.stopPropagation();
      onPrimaryClickOverride();
      return;
    }
    stepNow()?.run(press);
  };

  return {
    activate,
    can: step.use,
    actsThrough,
    boardChoice: boardChoiceObjectIds.has(objectId) ? boardChoice : null,
    attachmentsActionable,
    showAttachmentFan,
    blockDraft,
    isMobile,
  };
}
