import { useEffect, useLayoutEffect, useRef } from "react";

import { useGameStore } from "../../stores/gameStore.ts";
import type { SoloView } from "../../stores/preferencesStore.ts";
import { useUiStore } from "../../stores/uiStore.ts";

function picksNow() {
  const {
    selectedAttackers, attackTargetAssignments, attackTargetDraft, attackAim, attackerBands, blockerAssignments, pendingBlocker,
    selectedCardIds,
  } = useUiStore.getState();
  return {
    selectedAttackers, attackTargetAssignments, attackTargetDraft, attackAim, attackerBands, blockerAssignments, pendingBlocker,
    selectedCardIds,
  };
}

/**
 * Keeps what the player has picked and not yet sent (attackers and their targets, blocks, cards of a choice) when the
 * other view takes over in the middle of a decision. The buttons of the view that leaves clear all of it, as they must
 * when the decision itself is over; so must a change of the view that comes along with another decision.
 */
export function useKeepPicksAcross(view: SoloView): void {
  const decision = useGameStore((s) => s.waitingFor);
  const last = useRef({ view, decision });
  const kept = useRef<ReturnType<typeof picksNow> | null>(null);

  // Before the leaving view's effects are cleaned up, which happens after every layout effect.
  useLayoutEffect(() => {
    if (last.current.view !== view && last.current.decision === decision) kept.current = picksNow();
    last.current = { view, decision };
  }, [decision, view]);

  // After the arriving view's own effects, which run before those of the page around it.
  useEffect(() => {
    if (kept.current) useUiStore.setState(kept.current);
    kept.current = null;
  }, [view]);
}
