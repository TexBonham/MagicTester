import { useEffect, useRef, useState, type RefObject } from "react";

import { FOCUS_RING } from "./tableTheme.ts";

interface Hint {
  /** What is there, for the button's name. */
  label: string;
  /** What is written on the button beside the arrow, where there is room for it. */
  text?: string;
  /** A second line under that. */
  detail?: string;
}

interface ScrollHintsProps {
  /** The scrolled element, with its whole content in one child. It and these hints share a positioned parent; for `y`
   *  that is a column, in which the hints take a line of their own below the element. */
  area: RefObject<HTMLElement | null>;
  axis: "x" | "y";
  before: Hint;
  after: Hint;
}

type Hidden = { before: boolean; after: boolean };
const NOTHING_HIDDEN: Hidden = { before: false, after: false };
/** The width of a card in hand and the gap to the next: what stays in sight when the hand goes on by a page. */
const ONE_CARD = 130;

/**
 * Says what lies outside a scrolled area, and goes there. A scrollbar alone may not show, and an edge may fall exactly
 * between two cards.
 */
export function ScrollHints({ area, axis, before, after }: ScrollHintsProps) {
  const [hidden, setHidden] = useState(NOTHING_HIDDEN);
  const line = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const element = area.current;
    if (!element) return undefined;
    const measure = () => {
      const [start, room, length] = axis === "y"
        ? [element.scrollTop, element.clientHeight, element.scrollHeight]
        : [element.scrollLeft, element.clientWidth, element.scrollWidth];
      // The line of the hints takes room from the area: it must not be the only reason for itself.
      const fits = length <= room + (line.current?.offsetHeight ?? 0) + 1;
      const now = fits ? NOTHING_HIDDEN : { before: start > 1, after: start + room < length - 1 };
      setHidden((was) => (was.before === now.before && was.after === now.after ? was : now));
    };
    measure();
    element.addEventListener("scroll", measure, { passive: true });
    const observer = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(measure);
    observer?.observe(element);
    if (element.firstElementChild) observer?.observe(element.firstElementChild);
    return () => {
      element.removeEventListener("scroll", measure);
      observer?.disconnect();
    };
  }, [area, axis]);

  const go = (forward: boolean) => {
    const element = area.current;
    if (!element) return;
    if (axis === "y") element.scrollTop = forward ? element.scrollHeight : 0;
    else element.scrollLeft += (forward ? 1 : -1) * Math.max(element.clientWidth - ONE_CARD, element.clientWidth / 2);
  };
  const button = (side: "before" | "after", { label, text, detail }: Hint, place: string) => hidden[side] && (
    <button
      type="button"
      aria-label={label}
      onClick={() => go(side === "after")}
      className={`absolute cursor-pointer rounded-md border border-table-outline bg-table-panel font-semibold text-table-ink hover:bg-table-step ${FOCUS_RING} ${place}`}
    >
      <span aria-hidden>{ARROW[axis][side]}</span>
      {text && ` ${text}`}
      {detail && <span className="font-normal text-table-quiet">{` ${detail}`}</span>}
    </button>
  );
  const shade = (side: "before" | "after", place: string) => hidden[side]
    && <span aria-hidden className={`pointer-events-none absolute z-2 from-table-page to-transparent ${place}`} />;

  if (axis === "x") {
    return (
      <>
        {shade("before", "inset-y-0 left-0 w-6 bg-linear-to-r")}
        {shade("after", "inset-y-0 right-0 w-6 bg-linear-to-l")}
        {button("before", before, `${ROUND} left-1`)}
        {button("after", after, `${ROUND} right-1`)}
      </>
    );
  }
  if (!hidden.before && !hidden.after) return null;
  return (
    <>
      {shade("before", "inset-x-0 top-0 h-3 bg-linear-to-b")}
      <div ref={line} className="relative h-(--table-hint-line) flex-none">
        {shade("after", "inset-x-0 bottom-full h-3 bg-linear-to-t")}
        {button("before", before, `${IN_LINE} right-0`)}
        {button("after", after, `${IN_LINE} left-0`)}
      </div>
    </>
  );
}

const ARROW = { y: { before: "↑", after: "↓" }, x: { before: "←", after: "→" } } as const;
/** In the hand, on the picture of a card. */
const ROUND = "z-2 top-1/2 size-10 -translate-y-1/2 text-xl/none";
/** Below the rows. The room to press is 40 px high, as everywhere. */
const IN_LINE = "bottom-0 h-[26px] px-3 text-[13px]/none before:absolute before:-inset-x-px before:-inset-y-2";
