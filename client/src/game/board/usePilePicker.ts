import { useMemo } from "react";

import type { ObjectId } from "../../adapter/types.ts";
import { useBoardInteractionState } from "../../components/board/BoardInteractionContext.tsx";
import { useGameStore } from "../../stores/gameStore.ts";
import { useUiStore } from "../../stores/uiStore.ts";
import {
  blockTargetSelection,
  partitionBlockTargets,
  type BlockTargetStack,
} from "../../utils/combat.ts";
import {
  boardChoiceMaxSelection,
  buildBoardChoiceAction,
  getBoardChoiceView,
  getWaitingForObjectChoiceIds,
  isBoardChoiceImmediate,
  type BoardChoiceView,
} from "../../viewmodel/gameStateView.ts";
import { canPickBlocker, canToggleBlock, replaceBlockGroup, useBlockDraft } from "../choiceDraft.ts";
import { dispatchAction } from "../dispatch.ts";

/** How many of some members are picked. The members are alike, so only their number matters. */
export interface PileCount {
  picked: number;
  /** The most that can be picked now. */
  max: number;
  /** Picks the first `count` of them, in place of those picked before. */
  commit(count: number): void;
}

/** What the running prompt can take from a pile, and how it asks for it. */
export type PilePick = {
  /** The members that can be picked. */
  eligibleIds: ObjectId[];
} & (
  | ({ asks: "count"; mode: "attackers" | "tap" } & PileCount)
  | ({ asks: "count"; mode: "boardChoice"; choice: BoardChoiceView } & PileCount)
  /** Attackers for the picked blocker, in stacks that differ for the block. */
  | { asks: "stacks"; mode: "blockTargets"; blockerId: ObjectId; stacks: (BlockTargetStack & PileCount)[] }
  /** One member answers the prompt. */
  | { asks: "member"; mode: "blockers" | "equip" | "target"; commitOne(id: ObjectId): void }
  | { asks: "member"; mode: "boardChoice"; choice: BoardChoiceView; commitOne(id: ObjectId): void }
);

/**
 * Which members of a pile the running prompt can take, and how to pick them;
 * null when it takes none. Any pile, whatever its size. Reads the enclosing
 * `BoardInteractionContext`.
 */
export function usePilePicker(ids: readonly ObjectId[]): PilePick | null {
  const { offer, assignments: blockerAssignments, canAct: canActForWaitingState } = useBlockDraft();
  const combatMode = useUiStore((s) => s.combatMode);
  const selectedAttackers = useUiStore((s) => s.selectedAttackers);
  const setGroupSelectedAttackers = useUiStore((s) => s.setGroupSelectedAttackers);
  const pendingBlocker = useUiStore((s) => (offer ? s.pendingBlocker : null));
  const combatClickHandler = useUiStore((s) => s.combatClickHandler);
  const selectedCardIds = useUiStore((s) => s.selectedCardIds);
  const setGroupSelectedCards = useUiStore((s) => s.setGroupSelectedCards);
  const waitingFor = useGameStore((s) => s.waitingFor);
  const gameObjects = useGameStore((s) => s.gameState?.objects);
  const combatAttackers = useGameStore((s) => s.gameState?.combat?.attackers);
  const { boardChoiceObjectIds, validAttackerIds, validTargetObjectIds } = useBoardInteractionState();

  return useMemo<PilePick | null>(() => {
    if (ids.length === 0 || !canActForWaitingState) return null;
    const members = new Set(ids);
    const outsidePile = (selected: readonly ObjectId[]) => selected.filter((id) => !members.has(id)).length;

    const boardChoice = getBoardChoiceView(waitingFor, gameObjects);
    if (boardChoice) {
      const eligibleIds = ids.filter((id) => boardChoiceObjectIds.has(id));
      if (eligibleIds.length === 0) return null;
      if (isBoardChoiceImmediate(boardChoice)) {
        return {
          asks: "member",
          mode: "boardChoice",
          eligibleIds,
          choice: boardChoice,
          commitOne: (id) => dispatchAction(buildBoardChoiceAction(boardChoice, [id])),
        };
      }
      // The cap accounts for selections already made in other groups so the
      // choice-wide count limit can't be exceeded.
      const maxSelection = boardChoiceMaxSelection(boardChoice);
      const outside = outsidePile(selectedCardIds.filter((id) => boardChoice.objectIds.includes(id)));
      const max = maxSelection == null
        ? eligibleIds.length
        : Math.min(eligibleIds.length, Math.max(0, maxSelection - outside));
      return {
        asks: "count",
        mode: "boardChoice",
        eligibleIds,
        choice: boardChoice,
        picked: eligibleIds.filter((id) => selectedCardIds.includes(id)).length,
        max,
        commit: (count) => setGroupSelectedCards([...ids], firstOf(eligibleIds, count, max)),
      };
    }

    if (combatMode === "attackers") {
      const eligibleIds = ids.filter((id) => validAttackerIds.has(id));
      if (eligibleIds.length === 0) return null;
      const max = eligibleIds.length;
      return {
        asks: "count",
        mode: "attackers",
        eligibleIds,
        picked: eligibleIds.filter((id) => selectedAttackers.includes(id)).length,
        max,
        commit: (count) => setGroupSelectedAttackers([...ids], firstOf(eligibleIds, count, max)),
      };
    }

    if (combatMode === "blockers" && waitingFor?.type === "DeclareBlockers" && pendingBlocker !== null) {
      // A pile of ATTACKERS with a blocker pending: assign that blocker onto
      // one or more members. Never matches the same group as the own-blockers
      // branch below — a group is per controller, and attackers and this
      // defender's blockers belong to different controllers.
      const validTargetsForPending = new Set(waitingFor.data.valid_block_targets[pendingBlocker] ?? []);
      const held = blockerAssignments.get(pendingBlocker);
      const eligibleIds = ids.filter((id) => validTargetsForPending.has(id) || held?.has(id));
      if (eligibleIds.some((id) => canToggleBlock(offer, blockerAssignments, pendingBlocker, id))) {
        const stacks = partitionBlockTargets(eligibleIds, pendingBlocker, {
          attackers: combatAttackers,
          blockerAssignments,
          blockRequirements: waitingFor.data.block_requirements,
          blockerConstraints: waitingFor.data.blocker_constraints,
          mustBeBlockedTargets: waitingFor.data.must_be_blocked_targets,
          blockRooms: offer?.rooms,
        });
        return {
          asks: "stacks",
          mode: "blockTargets",
          eligibleIds,
          blockerId: pendingBlocker,
          stacks: stacks.map((stack) => ({
            ...stack,
            picked: stack.assignedIds.length,
            max: stack.maxAssignable,
            commit: (count) =>
              replaceBlockGroup(offer, pendingBlocker, stack.ids, blockTargetSelection(stack, count)),
          })),
        };
      }
    }

    if (combatMode === "blockers" && waitingFor?.type === "DeclareBlockers" && combatClickHandler) {
      const eligibleIds = ids.filter((id) => canPickBlocker(offer, blockerAssignments, id));
      return eligibleIds.length > 0
        ? { asks: "member", mode: "blockers", eligibleIds, commitOne: combatClickHandler }
        : null;
    }

    if (waitingFor?.type === "EquipTarget") {
      const { equipment_id, valid_targets } = waitingFor.data;
      const validEquipTargetIds = new Set(valid_targets);
      const eligibleIds = ids.filter((id) => validEquipTargetIds.has(id) && validTargetObjectIds.has(id));
      return eligibleIds.length > 0
        ? {
          asks: "member",
          mode: "equip",
          eligibleIds,
          commitOne: (id) => dispatchAction({ type: "Equip", data: { equipment_id, target_id: id } }),
        }
        : null;
    }

    const objectChoiceIds = new Set(getWaitingForObjectChoiceIds(waitingFor));
    const targetEligibleIds = ids.filter((id) => objectChoiceIds.has(id) && validTargetObjectIds.has(id));
    if (targetEligibleIds.length > 0) {
      return {
        asks: "member",
        mode: "target",
        eligibleIds: targetEligibleIds,
        commitOne: (id) => dispatchAction({ type: "ChooseTarget", data: { target: { Object: id } } }),
      };
    }

    if (waitingFor?.type === "PayCost" && waitingFor.data.kind.type === "TapCreatures") {
      const { choices, count: required } = waitingFor.data;
      const tappableIds = new Set(choices);
      const eligibleIds = ids.filter((id) => tappableIds.has(id));
      if (eligibleIds.length === 0) return null;
      const max = Math.min(eligibleIds.length, Math.max(0, required - outsidePile(selectedCardIds)));
      return {
        asks: "count",
        mode: "tap",
        eligibleIds,
        picked: Math.min(eligibleIds.filter((id) => selectedCardIds.includes(id)).length, max),
        max,
        commit: (count) => setGroupSelectedCards([...ids], firstOf(eligibleIds, count, max)),
      };
    }

    return null;
  }, [
    blockerAssignments,
    boardChoiceObjectIds,
    canActForWaitingState,
    combatAttackers,
    combatClickHandler,
    combatMode,
    gameObjects,
    ids,
    offer,
    pendingBlocker,
    selectedAttackers,
    selectedCardIds,
    setGroupSelectedAttackers,
    setGroupSelectedCards,
    validAttackerIds,
    validTargetObjectIds,
    waitingFor,
  ]);
}

function firstOf(eligibleIds: readonly ObjectId[], count: number, max: number): ObjectId[] {
  return eligibleIds.slice(0, Math.max(0, Math.min(count, max)));
}
