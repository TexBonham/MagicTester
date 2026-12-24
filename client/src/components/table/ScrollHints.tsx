import { useEffect, useState, type RefObject } from "react";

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
  /** The scrolled element, with its whole content in one child. It and these hints share a positioned parent. */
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
 * Says at the edge of a scrolled area what lies behind that edge, and goes there. A scrollbar alone may not show, and an
 * edge may fall exactly between two cards.
 */
export function ScrollHints({ area, axis, before, after }: ScrollHintsProps) {
  const [hidden, setHidden] = useState(NOTHING_HIDDEN);
  useEffect(() => {
    const element = area.current;
    if (!element) return undefined;
    const measure = () => {
      const [start, room, length] = axis === "y"
        ? [element.scrollTop, element.clientHeight, element.scrollHeight]
        : [element.scrollLeft, element.clientWidth, element.scrollWidth];
      const now = { before: start > 1, after: start + room < length - 1 };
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
    else element.scrollLeft += (forward ? 1 : -1) * (element.clientWidth - ONE_CARD);
  };
  const button = `absolute z-2 flex cursor-pointer items-center justify-center rounded-md border border-table-outline bg-table-panel text-[13px]/[1.15] font-semibold text-table-ink hover:bg-table-step ${FOCUS_RING}`;
  // Beside the cards, under the names of the rows; in the hand on the picture of a card.
  const place = axis === "y"
    ? { box: "left-1 min-h-10 w-[104px] gap-1 px-1.5 py-1", before: "top-1", after: "bottom-1", arrows: ["↑", "↓"] }
    : { box: "top-1/2 size-10 -translate-y-1/2 text-xl/none", before: "left-1", after: "right-1", arrows: ["←", "→"] };
  const shade = axis === "y" ? "inset-x-0 h-6" : "inset-y-0 w-6";
  const edge = (side: "before" | "after", { label, text, detail }: Hint) => hidden[side] && (
    <>
      <span aria-hidden className={`pointer-events-none absolute z-2 from-table-page to-transparent ${SHADE[axis][side]}`} />
      <button
        type="button"
        aria-label={label}
        onClick={() => go(side === "after")}
        className={`absolute z-2 cursor-pointer rounded-md border border-table-outline bg-table-panel font-semibold text-table-ink hover:bg-table-step ${FOCUS_RING} ${BUTTON[axis][side]}`}
      >
        <span aria-hidden>{ARROW[axis][side]}</span>
        {text && ` ${text}`}
        {detail && <span className="block font-normal text-table-quiet">{detail}</span>}
      </button>
    </>
  );
  return <>{edge("before", before)}{edge("after", after)}</>;
}

const ARROW = { y: { before: "↑", after: "↓" }, x: { before: "←", after: "→" } } as const;
const SHADE = {
  y: { before: "inset-x-0 top-0 h-6 bg-linear-to-b", after: "inset-x-0 bottom-0 h-6 bg-linear-to-t" },
  x: { before: "inset-y-0 left-0 w-6 bg-linear-to-r", after: "inset-y-0 right-0 w-6 bg-linear-to-l" },
} as const;
// Beside the cards, over the names of the rows; in the hand on the picture of a card.
const COLUMN = "left-1 min-h-10 w-[104px] px-2 py-1 text-left text-[13px]/[1.2]", ROUND = "top-1/2 size-10 -translate-y-1/2 text-xl/none";
const BUTTON = {
  y: { before: `${COLUMN} top-1`, after: `${COLUMN} bottom-1` },
  x: { before: `${ROUND} left-1`, after: `${ROUND} right-1` },
} as const;
