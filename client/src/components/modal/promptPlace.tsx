import { useCallback, useState } from "react";

/**
 * An element of the page's own for the prompts to be drawn in (`createPortal`), which `PromptPlace` puts where they
 * belong at the moment. So they can move between the board and a box without being made anew: what was entered in them
 * stays.
 */
export function usePromptElement(): HTMLElement {
  const [element] = useState(() => {
    const created = document.createElement("div");
    created.style.display = "contents";
    return created;
  });
  return element;
}

/** The place where the prompts are drawn. There is one at a time, and it stands before them in the page, so that they are
 *  part of it already when they measure themselves or take the focus. */
export function PromptPlace({ element }: { element: HTMLElement }) {
  const hold = useCallback((place: HTMLElement | null) => place?.append(element), [element]);
  return <div ref={hold} className="contents" />;
}
