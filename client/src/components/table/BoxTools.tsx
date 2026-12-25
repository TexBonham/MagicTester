import type { ReactNode } from "react";

import type { DecisionButton } from "../../game/decision/decisionButton.ts";
import { MayTriggerAutoChoiceList } from "../board/MayTriggerAutoChoiceList.tsx";
import { PriorityYieldList } from "../board/PriorityYieldList.tsx";
import { PriorityModeChip } from "../controls/PriorityModeChip.tsx";
import { SoloToolbar } from "../solo/SoloToolbar.tsx";
import { TOOL_BUTTON } from "./tableTheme.ts";
import type { UndoAction } from "./useUndo.ts";

interface BoxToolsProps {
  /** Null where Undo is one of the decision's own buttons, or there is nothing to take back. */
  undo: UndoAction | null;
  /** Null with fewer than two entries on the stack. */
  resolveAll: DecisionButton | null;
  menu: ReactNode;
  /** The engine doesn't answer: only the menus take input. */
  connectionLost: boolean;
}

/** The small buttons at the end of the decision box, there at every moment. */
export function BoxTools({ undo, resolveAll, menu, connectionLost }: BoxToolsProps) {
  return (
    <div data-box-tools="" className="flex flex-none flex-wrap items-center gap-1.5">
      <div inert={connectionLost} className="contents">
        {undo && <ToolButton {...undo} />}
        <PriorityModeChip look="tool" />
        {resolveAll && <ToolButton {...resolveAll} action="resolveAll" />}
        <PriorityYieldList look="tool" />
        <MayTriggerAutoChoiceList look="tool" />
      </div>
      <div className="ml-auto flex gap-1.5">
        <SoloToolbar look="tool" />
        {menu}
      </div>
    </div>
  );
}

function ToolButton({ action, label, disabled, press }: DecisionButton & { action: string }) {
  return (
    <button
      type="button"
      data-corner-press={action}
      data-undo-button={action === "undo" ? "" : undefined}
      disabled={disabled}
      onClick={press}
      className={`${TOOL_BUTTON} disabled:cursor-default disabled:text-table-quiet`}
    >
      {label}
    </button>
  );
}
