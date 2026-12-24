// Stand-in until Task 6: the classic board's buttons in the box's place. The dialogs are still drawn over the page.
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";

import { ActionButton } from "../board/ActionButton.tsx";
import { UndoButton } from "../board/UndoButton.tsx";
import { PriorityModeChip } from "../controls/PriorityModeChip.tsx";
import { SoloToolbar } from "../solo/SoloToolbar.tsx";

export interface DecisionBoxProps {
  /** The game menu's button, for the line of tools. */
  menu: ReactNode;
  /** The engine doesn't answer: nothing can be decided. The menus stay in reach. */
  connectionLost: boolean;
}

export function DecisionBox({ menu, connectionLost }: DecisionBoxProps) {
  const { t } = useTranslation("game");
  return (
    <section
      aria-label={t("solo.table.sections.decision")}
      className="flex flex-none flex-col gap-3 rounded-md border-2 border-table-outline bg-table-panel p-3.5"
    >
      <div inert={connectionLost} className="contents">
        <ActionButton />
      </div>
      <div className="flex items-center gap-2">
        <div inert={connectionLost} className="contents">
          <UndoButton />
          <PriorityModeChip />
        </div>
        <SoloToolbar look="tool" />
        {menu}
      </div>
    </section>
  );
}
