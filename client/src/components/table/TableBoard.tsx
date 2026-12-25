import type { ReactNode } from "react";

import { useBoardInteractionValue } from "../../game/board/useBoardInteractionValue.ts";
import { BoardInteractionContext } from "../board/BoardInteractionContext.tsx";
import { TableMarksContext, useTableMarksValue } from "./tableMarks.ts";

/** Gives the cards of the table view what they can be used for now, and what else is going on around them. */
export function TableBoard({ children }: { children: ReactNode }) {
  return (
    <BoardInteractionContext.Provider value={useBoardInteractionValue()}>
      <Marks>{children}</Marks>
    </BoardInteractionContext.Provider>
  );
}

function Marks({ children }: { children: ReactNode }) {
  return <TableMarksContext.Provider value={useTableMarksValue()}>{children}</TableMarksContext.Provider>;
}
