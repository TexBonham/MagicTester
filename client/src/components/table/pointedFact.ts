import { create } from "zustand";

import { useUiStore } from "../../stores/uiStore.ts";
import type { GameFact } from "./playerFacts.ts";

/** Something that is no card and that the player points at: the preview explains it in the card's place. */
export const usePointedFact = create<{ fact: GameFact | null }>(() => ({ fact: null }));

/** Takes it out of the preview, unless the player points at the next one already. */
export const leaveFact = (text: string) => usePointedFact.setState((now) => (now.fact?.text === text ? { fact: null } : now));

/** What a button needs so that the preview explains `fact` while the mouse or the keyboard's focus is on it. */
export function factPointing(fact: GameFact) {
  const show = () => {
    // A card that was clicked stays in the preview until the player points at something else, as now.
    useUiStore.getState().dismissPreview();
    usePointedFact.setState({ fact });
  };
  const leave = () => leaveFact(fact.text);
  return { onPointerEnter: show, onPointerLeave: leave, onFocus: show, onBlur: leave, onClick: show };
}
