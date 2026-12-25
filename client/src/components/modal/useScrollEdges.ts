import { useCallback, useEffect, useState, type RefObject } from "react";

export type ScrollEdges = {
  canScrollUp: boolean;
  canScrollDown: boolean;
};

/**
 * Whether `scrollerRef`'s element can scroll further up or down. Overlay
 * scrollbars (macOS, touch) are invisible until the user scrolls, so a clipped
 * list reads as complete; ScrollEdgeFades makes the overflow explicit.
 * `content` re-subscribes when what the scroller holds changes.
 */
export function useScrollEdges(scrollerRef: RefObject<HTMLElement | null>, content: unknown): ScrollEdges {
  const [canScrollUp, setCanScrollUp] = useState(false);
  const [canScrollDown, setCanScrollDown] = useState(false);

  const updateScrollState = useCallback(() => {
    const el = scrollerRef.current;
    if (!el) return;
    setCanScrollUp(el.scrollTop > 1);
    setCanScrollDown(el.scrollTop < el.scrollHeight - el.clientHeight - 1);
  }, [scrollerRef]);

  useEffect(() => {
    const el = scrollerRef.current;
    if (!el) return;
    updateScrollState();
    const observer = new ResizeObserver(updateScrollState);
    observer.observe(el);
    for (const child of Array.from(el.children)) observer.observe(child);
    el.addEventListener("scroll", updateScrollState, { passive: true });
    return () => {
      observer.disconnect();
      el.removeEventListener("scroll", updateScrollState);
    };
  }, [scrollerRef, updateScrollState, content]);

  return { canScrollUp, canScrollDown };
}
