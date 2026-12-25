import { useEffect, useRef, type ReactNode } from "react";

import { useGameStore } from "../../stores/gameStore.ts";
import { useUiStore } from "../../stores/uiStore.ts";
import { useCornerPressGuard } from "../board/useCornerPressGuard.ts";

/** The question that a prompt's buttons answer: another one, once the engine or a click has asked the next. A payment
 *  stays the same one while lands are tapped for it, although each tap brings a new board. */
const openQuestion = () => {
  const { waitingFor } = useGameStore.getState();
  return useUiStore.getState().pendingAbilityChoice ?? (waitingFor?.type === "ManaPayment" ? waitingFor.type : waitingFor);
};

const TEXT_FIELD = "input, textarea, [contenteditable]";

/** The repeats of a held Enter or Space: they would press the button that has the focus again, at the next question. */
function dropHeldKey(event: KeyboardEvent): void {
  if (!event.repeat || (event.key !== "Enter" && event.key !== " ")) return;
  if (event.key === " " && (event.target as Element).matches(TEXT_FIELD)) return;
  event.preventDefault();
  event.stopPropagation();
}

/**
 * Around the box and the stack, where the game's questions are answered one after the other. The next one stands in the
 * same place, so the second click of a double click and a held key would answer it too, unread. The listeners are the
 * browser's own: the prompts are drawn in the box by the page, and React would not tell the box.
 */
export function QuestionGuard({ children }: { children: ReactNode }) {
  const place = useRef<HTMLDivElement>(null);
  const { onPointerDownCapture, onClickCapture } = useCornerPressGuard(openQuestion);
  useEffect(() => {
    const element = place.current;
    if (!element) return undefined;
    element.addEventListener("pointerdown", onPointerDownCapture, true);
    element.addEventListener("click", onClickCapture, true);
    element.addEventListener("keydown", dropHeldKey, true);
    return () => {
      element.removeEventListener("pointerdown", onPointerDownCapture, true);
      element.removeEventListener("click", onClickCapture, true);
      element.removeEventListener("keydown", dropHeldKey, true);
    };
  }, [onClickCapture, onPointerDownCapture]);
  return <div ref={place} className="contents">{children}</div>;
}
