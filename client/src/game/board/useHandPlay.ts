import { useCallback, useMemo } from "react";

import type { ObjectAction, ObjectId } from "../../adapter/types.ts";
import { useCanActForWaitingState } from "../../hooks/usePlayerId.ts";
import { useGameStore } from "../../stores/gameStore.ts";
import { useUiStore } from "../../stores/uiStore.ts";
import {
  collectObjectActions,
  isPlayOrCastAction,
  resolveSingleActionDispatch,
} from "../../viewmodel/cardActionChoice.ts";
import { dispatchAction, dispatchActionWithOutcome, type DispatchOutcome } from "../dispatch.ts";

/** What a card's own next step is when it is released as a play. */
type PlayPlan =
  | { readonly kind: "dispatch"; readonly action: ObjectAction }
  | { readonly kind: "choose"; readonly actions: ObjectAction[] };

export interface HandPlay {
  /** Plays the card, or asks which of its actions is meant. Does nothing with a card that can't be played now. */
  play(objectId: ObjectId): void;
  /** The player has priority and the engine offers an action for the card. */
  playable(objectId: ObjectId): boolean;
  /**
   * A drag release's submission. Returns the settlement so the gesture can
   * hold the pose only on `applied`; a null answer means the release opened the
   * existing choice modal and there is no dispatch to settle.
   */
  release(objectId: ObjectId, source: "hand" | "wing"): Promise<DispatchOutcome | null>;
  hasPriority: boolean;
  /** Every object the engine offers an action for, also while the player has no priority. */
  offeredIds: ReadonlySet<ObjectId>;
}

/** Playing cards from the hand, and those beside it that can be played from another zone. */
export function useHandPlay(): HandPlay {
  const objects = useGameStore((s) => s.gameState?.objects);
  const legalActionsByObject = useGameStore((s) => s.legalActionsByObject);
  const leaveInspect = useUiStore((s) => s.leaveInspect);
  const setPendingAbilityChoice = useUiStore((s) => s.setPendingAbilityChoice);
  const canActForWaitingState = useCanActForWaitingState();
  const hasPriority = useGameStore((s) =>
    canActForWaitingState && s.waitingFor?.type === "Priority",
  );

  const offeredIds = useMemo(() => {
    return new Set(Object.keys(legalActionsByObject ?? {}).map(Number));
  }, [legalActionsByObject]);

  /** The card's available next step, shared by tap and release. */
  const planPlay = useCallback(
    (objectId: ObjectId): PlayPlan | null => {
      if (!hasPriority || !objects) return null;
      const obj = objects[objectId];
      if (!obj) return null;
      const allActions = collectObjectActions(legalActionsByObject, objectId);
      if (allActions.length === 0) return null;
      // #506: a lone card-consuming action (cycling / Channel — its cost
      // discards the card, CR 702.29a) must surface the choice modal so the
      // player explicitly opts in. resolveSingleActionDispatch is the single
      // decision authority.
      const auto = resolveSingleActionDispatch(allActions, obj);
      return auto
        ? { kind: "dispatch", action: auto }
        : { kind: "choose", actions: allActions };
    },
    [hasPriority, objects, legalActionsByObject],
  );

  const choose = useCallback(
    (objectId: ObjectId, actions: ObjectAction[]) => {
      // The chooser rings this card; a zoom still open over it would hide the
      // ring, so close the zoom synchronously.
      useUiStore.getState().dismissPreview();
      setPendingAbilityChoice({ objectId, actions });
    },
    [setPendingAbilityChoice],
  );

  const play = useCallback(
    (objectId: ObjectId) => {
      const plan = planPlay(objectId);
      if (!plan) return;
      leaveInspect(objectId);
      if (plan.kind === "dispatch") dispatchAction(plan.action);
      else choose(objectId, plan.actions);
    },
    [planPlay, leaveInspect, choose],
  );

  const release = useCallback(
    async (objectId: ObjectId, source: "hand" | "wing"): Promise<DispatchOutcome | null> => {
      const plan = planPlay(objectId);
      if (!plan) return { status: "refused", error: new Error("No playable action") };
      leaveInspect(objectId);
      if (plan.kind === "choose") {
        choose(objectId, plan.actions);
        return null;
      }
      if (source === "hand" && !isPlayOrCastAction(plan.action)) {
        // A hand release must not auto-activate a lone non-cast offer.
        choose(objectId, [plan.action]);
        return null;
      }
      return dispatchActionWithOutcome(plan.action);
    },
    [planPlay, leaveInspect, choose],
  );

  const playable = useCallback(
    (objectId: ObjectId) => hasPriority && offeredIds.has(objectId),
    [hasPriority, offeredIds],
  );

  return { play, playable, release, hasPriority, offeredIds };
}
