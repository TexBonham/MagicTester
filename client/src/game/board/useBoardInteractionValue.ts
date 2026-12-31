import { useMemo } from "react";

import type { BoardInteractionState } from "../../components/board/BoardInteractionContext.tsx";
import { usePlayerId } from "../../hooks/usePlayerId.ts";
import { useStateDisplay } from "../../hooks/useStateDisplay.ts";
import { useGameStore } from "../../stores/gameStore.ts";
import { useUiStore } from "../../stores/uiStore.ts";
import { deriveActivationAffordances } from "../../viewmodel/cardActionChoice.ts";
import { blockingCreatures } from "../../viewmodel/combatView.ts";
import {
  getBattlefieldSacrificeChoice,
  getBoardChoiceView,
  getWaitingForObjectChoiceIds,
} from "../../viewmodel/gameStateView.ts";
import { blockEditTargets, useBlockDraft } from "../choiceDraft.ts";
import { offeredAttackers } from "./offeredAttackers.ts";

/** What the permanents of a board can be used for right now: the value a board
 *  gives its `BoardInteractionContext.Provider`. Call it once per board. */
export function useBoardInteractionValue(): BoardInteractionState {
  const gameState = useGameStore((s) => s.gameState);
  const waitingFor = useGameStore((s) => s.waitingFor);
  const stateDisplay = useStateDisplay();
  const legalActionsByObject = useGameStore((s) => s.legalActionsByObject);
  const { offer: blockOffer, assignments: draftAssignments, canAct: canActForWaitingState } = useBlockDraft();
  const localPlayerId = usePlayerId();
  const pendingBlocker = useUiStore((s) => (blockOffer ? s.pendingBlocker : null));

  return useMemo(() => {
    // THE single authority (viewmodel/cardActionChoice.ts). Computed BEFORE the
    // `!gameState?.objects` early return so both returns spread the same value and
    // no local shadow can exist: deleting the locals makes a stale shorthand key a
    // compile error (TS18004) instead of a silent board-wide regression.
    const affordances = deriveActivationAffordances(
      waitingFor,
      canActForWaitingState,
      legalActionsByObject,
      gameState?.objects,
    );
    const validTargetObjectIds = new Set<number>();
    const validAttackerIds = new Set<number>();
    const blockableAttackerIds = new Set<number>();
    const boardChoiceObjectIds = new Set<number>();
    const selectableSacrificeObjectIds = new Set<number>();
    const selectableManaCostCreatureIds = new Set<number>();
    const undoableTapObjectIds = new Set<number>();
    const committedAttackerIds = new Set<number>();
    const committedBlockerIds = blockingCreatures(gameState?.combat);
    const incomingAttackerCounts = new Map<number, number>();

    if (gameState?.combat?.attackers) {
      for (const attacker of gameState.combat.attackers) {
        committedAttackerIds.add(attacker.object_id);
        // Accumulate incoming-attack counts for permanent targets (Planeswalker,
        // Battle). Player targets are handled via HUD `underAttack` treatment.
        const t = attacker.attack_target;
        if (t.type === "Planeswalker" || t.type === "Battle") {
          incomingAttackerCounts.set(t.data, (incomingAttackerCounts.get(t.data) ?? 0) + 1);
        }
      }
    }

    // CR 605.3b: the engine publishes exactly the taps the live prompt lets
    // this viewer undo (`derived.undoable_mana_taps`), using the reducer's own
    // check — the prompt accepts `UntapLandForMana` and the tap's mana is still
    // in the pool — so the board never offers an undo the engine refuses.
    for (const objectId of gameState?.derived?.undoable_mana_taps ?? []) {
      undoableTapObjectIds.add(objectId);
    }

    // The same list as Attack with All (see ActionButton).
    for (const objectId of offeredAttackers(gameState, waitingFor, localPlayerId)) {
      validAttackerIds.add(objectId);
    }

    // CR 509.1a: combat.rs::get_valid_block_targets_for_player keeps only
    // attackers this defender's blockers may legally block, so the offered
    // targets are already seat-scoped — an attacker aimed at another opponent
    // never appears in this player's own DeclareBlockers prompt. Only the edits
    // the engine's block-draft rooms still allow (or a held edge's removal)
    // are highlighted, for the pending blocker or for every offered blocker.
    if (blockOffer) {
      const sources = pendingBlocker === null ? blockOffer.prompt.data.valid_blocker_ids : [pendingBlocker];
      for (const blocker of sources) {
        for (const objectId of blockEditTargets(blockOffer, draftAssignments, blocker)) {
          blockableAttackerIds.add(objectId);
        }
      }
    }

    if (canActForWaitingState) {
      for (const objectId of getWaitingForObjectChoiceIds(waitingFor)) {
        validTargetObjectIds.add(objectId);
      }
    }

    const sacrificeChoice = getBattlefieldSacrificeChoice(waitingFor);
    if (sacrificeChoice && canActForWaitingState) {
      for (const objectId of sacrificeChoice.objectIds) {
        selectableSacrificeObjectIds.add(objectId);
      }
    }

    const boardChoice = getBoardChoiceView(waitingFor, gameState?.objects, gameState?.allows_cancel_cast);
    if (boardChoice && canActForWaitingState) {
      for (const objectId of boardChoice.objectIds) {
        boardChoiceObjectIds.add(objectId);
      }
    }

    if (canActForWaitingState && waitingFor?.type === "EquipTarget") {
      for (const objectId of waitingFor.data.valid_targets) {
        validTargetObjectIds.add(objectId);
      }
    }

    if (canActForWaitingState && waitingFor?.type === "PayCost" && waitingFor.data.kind.type === "TapCreatures") {
      for (const objectId of waitingFor.data.choices) {
        selectableManaCostCreatureIds.add(objectId);
      }
    }

    if (!gameState?.objects) {
      return {
        ...affordances,
        blockableAttackerIds,
        boardChoiceObjectIds,
        committedAttackerIds,
        committedBlockerIds,
        incomingAttackerCounts,
        selectableSacrificeObjectIds,
        selectableManaCostCreatureIds,
        showActivationRings: stateDisplay.priorityPauseLit,
        undoableTapObjectIds,
        validAttackerIds,
        validTargetObjectIds,
      };
    }

    return {
      ...affordances,
      blockableAttackerIds,
      boardChoiceObjectIds,
      committedAttackerIds,
      committedBlockerIds,
      incomingAttackerCounts,
      selectableSacrificeObjectIds,
      selectableManaCostCreatureIds,
      showActivationRings: stateDisplay.priorityPauseLit,
      undoableTapObjectIds,
      validAttackerIds,
      validTargetObjectIds,
    };
  }, [
    blockOffer,
    canActForWaitingState,
    draftAssignments,
    gameState,
    legalActionsByObject,
    localPlayerId,
    pendingBlocker,
    stateDisplay.priorityPauseLit,
    waitingFor,
  ]);
}
