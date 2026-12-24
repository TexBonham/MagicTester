import { useEffect, useRef, type FocusEvent } from "react";

import type { ObjectId } from "../../adapter/types.ts";
import { useInspectHoverProps } from "../../hooks/useInspectHoverProps.ts";
import { hoverOwner, useUiStore } from "../../stores/uiStore.ts";

/**
 * What a card needs so that the preview shows it while the player points at it, with the mouse, a held finger or the
 * keyboard. The card itself only says so; who listens is the preview alone.
 */
export function useCardPointing(id: ObjectId) {
  const hoverProps = useInspectHoverProps();
  const ref = useRef<HTMLDivElement>(null);
  const shown = useRef(id);
  // A pile that has given away its front card is still under the pointer, with the next card in front.
  useEffect(() => {
    if (shown.current === id) return;
    const { inspectedObjectId, inspectObject } = useUiStore.getState();
    if (inspectedObjectId === shown.current && ref.current?.matches(":hover")) inspectObject(id);
    shown.current = id;
  }, [id]);
  return {
    ref,
    ...hoverProps(id),
    onFocus: () => useUiStore.getState().inspectObjectSticky(id, undefined, undefined, undefined, undefined, focusOwner(id)),
    onBlur: (event: FocusEvent) => {
      if (!event.currentTarget.contains(event.relatedTarget)) useUiStore.getState().closePreviewOf(focusOwner(id));
    },
  };
}
const focusOwner = (id: ObjectId) => `focus:${id}`;

/** Shows a card that a press has no other use for, until the player points at another one. */
export function showCard(id: ObjectId, pointerType?: string): void {
  const { inspectObjectSticky, selectObject } = useUiStore.getState();
  selectObject(id);
  inspectObjectSticky(id, undefined, undefined, undefined, undefined, hoverOwner(id), pointerType);
}
