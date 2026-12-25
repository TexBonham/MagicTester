import { type ReactNode, useId } from "react";

import type { DecisionButton } from "../../game/decision/decisionButton.ts";
import { EDGE, FOCUS_RING } from "./tableTheme.ts";

/** What the box is about: an ordinary decision, something an opponent aims, or an attack. */
export type BoxTone = "plain" | "aimed" | "attack";

/** The box's ground and edge. */
export const BOX_LOOK: Record<BoxTone, { className: string; edge: string | undefined }> = {
  plain: { className: "border-table-edge bg-table-panel", edge: undefined },
  aimed: { className: "bg-table-aimed-ground", edge: EDGE.aimed },
  attack: { className: "bg-table-attack-ground", edge: EDGE.attacking },
};

/** A button of the box. `action` names what it does, for `useCornerPressGuard`: a press counts only for the action that
 *  the button showed when it began. */
export type BoxAction = DecisionButton & { action: string };
/** The first button also says by its color what it goes on with. */
export type MainAction = BoxAction & { goes: "on" | "resolve" | "attack" };

const MAIN_GROUND: Record<MainAction["goes"], string> = {
  on: EDGE.usable,
  resolve: "var(--color-table-resolve)",
  attack: EDGE.attacking,
};

const BUTTON = `min-w-0 cursor-pointer rounded-md px-2 py-1 text-center leading-tight disabled:cursor-default ${FOCUS_RING}`;
const OUTLINED = "border border-table-outline text-table-ink enabled:hover:bg-white/5 disabled:border-table-hairline disabled:text-table-quiet";

interface DecisionCardProps {
  title: string;
  /** What to know and to do, in a sentence or two. Scrolls when it is longer than the room. */
  children?: ReactNode;
  main?: MainAction | null;
  second?: BoxAction | null;
  more?: readonly (BoxAction & { extra?: ReactNode })[];
}

/** One decision: what is asked, one sentence, and big buttons. */
export function DecisionCard({ title, children, main, second, more = [] }: DecisionCardProps) {
  const titleId = useId();
  return (
    <div data-table-decision="" role="group" aria-labelledby={titleId} className="flex min-h-0 flex-col gap-3">
      <div className="thin-scrollbar flex min-h-0 flex-col gap-3 overflow-y-auto [overflow-wrap:anywhere]">
        <h2 id={titleId} className="text-[19px]/[1.25] font-semibold">{title}</h2>
        {children}
      </div>
      {(main || second) && (
        <div className="flex flex-none gap-2">
          {main && (
            <button
              type="button"
              data-corner-press={main.action}
              disabled={main.disabled}
              onClick={main.press}
              style={main.disabled ? undefined : { background: MAIN_GROUND[main.goes] }}
              className={`${BUTTON} min-h-12 flex-1 text-base/tight font-semibold text-table-page enabled:hover:brightness-110 disabled:bg-table-step disabled:text-table-quiet`}
            >
              {main.label}
            </button>
          )}
          {second && (
            <button
              type="button"
              data-corner-press={second.action}
              disabled={second.disabled}
              onClick={second.press}
              className={`${BUTTON} ${OUTLINED} min-h-12 flex-1 text-base/tight font-medium`}
            >
              {second.label}
            </button>
          )}
        </div>
      )}
      {more.map(({ action, label, disabled, press, extra }) => (
        <button
          key={action}
          type="button"
          data-corner-press={action}
          disabled={disabled}
          onClick={press}
          className={`${BUTTON} ${OUTLINED} min-h-11 flex-none`}
        >
          {label}{extra}
        </button>
      ))}
    </div>
  );
}

/** A sentence of the decision. */
export function BoxText({ children }: { children: ReactNode }) {
  return <p className="text-table-text">{children}</p>;
}
