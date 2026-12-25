import { useEffect, useRef, type ReactNode } from "react";

import { useGameStore } from "../../stores/gameStore.ts";
import { useUiStore } from "../../stores/uiStore.ts";
import { useCornerPressGuard } from "../board/useCornerPressGuard.ts";

/** The question that a prompt's buttons answer: another one, once the engine or a click has asked the next. A payment
 *  stays the same one while lands are tapped for it, or while its phrase is said again and again (Toy Boat), although
 *  each tap and each saying brings a new board. */
const openQuestion = () => {
  const { waitingFor, gameState } = useGameStore.getState();
  const opened = useUiStore.getState().pendingAbilityChoice;
  if (opened) return opened;
  if (waitingFor?.type === "ManaPayment") return waitingFor.type;
  if (waitingFor?.type === "UnlessPayment" && waitingFor.data.cost.type === "SayPhrase") {
    return `${waitingFor.data.cost.type} ${gameState?.say_payment?.id}`;
  }
  return waitingFor;
};

const TEXT_FIELD = "input, textarea, [contenteditable]";

/** An option that drops them itself, and has to hear of them for that (`ChoiceModal`). */
const DROPS_HELD_KEYS = "[data-drops-held-keys]";

/** The repeats of a held Enter or Space: they would press the button that has the focus again, at the next question. */
function dropHeldKey(event: KeyboardEvent): void {
  if (!event.repeat || (event.key !== "Enter" && event.key !== " ")) return;
  const target = event.target as Element;
  if (event.key === " " && target.matches(TEXT_FIELD)) return;
  if (target.closest(DROPS_HELD_KEYS)) return;
  event.preventDefault();
  event.stopPropagation();
}

/**
 * Around the place where a solo game's questions are answered one after the other: the table view's box and stack, and
 * the prompts over the classic board. The next one stands in the same place, so the second click of a double click and a
 * held key would answer it too, unread. It stays there between the questions, or it would not know the click before. The
 * listeners are the browser's own: the prompts are drawn in that place by the page, and React would not tell it.
 *
 * Not for other games: their boards also change through the others, each with a new object for the question that is
 * still open, and presses on it would be lost.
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
