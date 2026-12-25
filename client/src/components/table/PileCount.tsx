import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { useBlockStackLabel } from "../../game/board/useBlockStackLabel.ts";
import { FOCUS_RING } from "./tableTheme.ts";
import type { TileCount } from "./useTableUse.ts";

const BADGE = "absolute -right-1 -top-1 z-1 flex h-[26px] min-w-[30px] items-center justify-center rounded-xl bg-table-ink px-[7px] font-table-card text-base/none font-bold tabular-nums text-table-page";

interface PileCountProps {
  /** How many cards the pile has. */
  count: number | "∞";
  /** What the pile is called, for the question. */
  name: string;
  /** Opens or closes the question "How many?", where the number has one to ask. */
  onAsk: (() => void) | null;
  asking: boolean;
}

/** The number on a pile. While some of its cards can be picked, a click on it asks how many. */
export function PileCount({ count, name, onAsk, asking }: PileCountProps) {
  const { t } = useTranslation("game");
  // Said in the name of the pile's own button.
  if (!onAsk) return <span aria-hidden className={`${BADGE} pointer-events-none`}>×{count}</span>;
  return (
    <button
      type="button"
      onClick={onAsk}
      aria-expanded={asking}
      aria-label={t("solo.table.howMany.of", { name })}
      // Its room to press is larger than it looks: 40 px each way, towards the inside of the card.
      className={`${BADGE} cursor-pointer outline-offset-2 before:absolute before:-bottom-3.5 before:-left-2.5 before:right-0 before:top-0 hover:bg-white focus-visible:outline-2 focus-visible:outline-table-ink`}
    >
      ×{count}
    </button>
  );
}

interface HowManyProps {
  name: string;
  counts: readonly TileCount[];
  onClose: () => void;
}

/** The question on the card itself. Every step counts at once, so there is nothing to confirm. */
export function HowMany({ name, counts, onClose }: HowManyProps) {
  const { t } = useTranslation("game");
  const labelOf = useBlockStackLabel();
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const pressed = (event: PointerEvent) => {
      // The pile's number is beside the question, and closes it by itself.
      if (!(event.target instanceof Node && box.current?.parentElement?.contains(event.target))) onClose();
    };
    // These two keys end the question wherever the focus is: a click on − or + leaves it nowhere, and there Enter would
    // end the turn.
    const typed = (event: KeyboardEvent) => {
      if (event.key !== "Escape" && event.key !== "Enter") return;
      if (event.key === "Enter" && event.target instanceof HTMLButtonElement) return;
      event.preventDefault();
      event.stopPropagation();
      onClose();
    };
    document.addEventListener("pointerdown", pressed, true);
    document.addEventListener("keydown", typed, true);
    return () => {
      document.removeEventListener("pointerdown", pressed, true);
      document.removeEventListener("keydown", typed, true);
    };
  }, [onClose]);
  return (
    <div
      ref={box}
      role="group"
      aria-label={t("solo.table.howMany.of", { name })}
      // As wide as a card also on a land that is less wide, and over the cards around it.
      className="absolute left-0 top-0 z-3 flex min-h-full w-[max(100%,142px)] flex-col justify-between rounded-md bg-table-panel text-table-ink shadow-[0_0_0_2px_var(--color-table-ink)]"
    >
      <span aria-hidden className="px-[7px] text-[13px]/[15px] font-semibold">{t("solo.table.howMany.title")}</span>
      {counts.map((count, index) => {
        const stepper = <Stepper key={index} count={count} autoFocus={index === 0} />;
        if (counts.length === 1 || !count.stack) return stepper;
        const label = labelOf(count.stack);
        return (
          <div key={count.stack.key} role="group" aria-label={label} className="mt-1 border-t border-table-hairline pt-1">
            <span aria-hidden className="block px-[7px] text-[13px]/[15px] text-table-soft [overflow-wrap:anywhere]">{label}</span>
            {stepper}
          </div>
        );
      })}
    </div>
  );
}

function Stepper({ count: { picked, max, commit }, autoFocus }: { count: TileCount; autoFocus: boolean }) {
  const { t } = useTranslation("game");
  // An empty field, on the way from 3 to 12, counts as none and stays empty.
  const [empty, setEmpty] = useState(false);
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (!autoFocus) return;
    input.current?.focus({ preventScroll: true });
    input.current?.select();
  }, [autoFocus]);
  const put = (count: number) => { setEmpty(false); commit(Math.max(0, Math.min(max, count))); };
  const step = `flex size-10 flex-none cursor-pointer items-center justify-center rounded text-xl/none font-semibold hover:bg-white/10 disabled:cursor-default disabled:opacity-40 ${FOCUS_RING}`;
  return (
    <span className="flex items-center">
      <button type="button" aria-label={t("solo.table.howMany.fewer")} disabled={picked <= 0} onClick={() => put(picked - 1)} className={step}>−</button>
      <input
        ref={input}
        role="spinbutton"
        inputMode="numeric"
        autoComplete="off"
        aria-label={t("solo.table.howMany.title")}
        aria-valuemin={0}
        aria-valuemax={max}
        aria-valuenow={picked}
        value={empty ? "" : picked}
        onChange={(event) => {
          const digits = event.target.value.replace(/\D/g, "");
          put(Number(digits));
          setEmpty(digits === "");
        }}
        onKeyDown={(event) => {
          if (event.key !== "ArrowUp" && event.key !== "ArrowDown") return;
          event.preventDefault();
          put(picked + (event.key === "ArrowUp" ? 1 : -1));
        }}
        className="h-8 w-0 min-w-0 flex-1 rounded bg-table-page text-center text-base/none font-bold tabular-nums focus:outline-2 focus:outline-table-ink"
      />
      <span className="flex-none pl-1 text-[13px] text-table-soft">{t("solo.table.howMany.max", { max })}</span>
      <button type="button" aria-label={t("solo.table.howMany.more")} disabled={picked >= max} onClick={() => put(picked + 1)} className={step}>+</button>
    </span>
  );
}
