import { type ReactNode } from "react";
import { Reorder } from "framer-motion";

import type { ObjectId } from "../../../adapter/types";
import { useHorizontalScroll } from "../../../hooks/useHorizontalScroll";
import { DIALOG_BOX_CARDS, useDialogSurface } from "../dialogSurface";

/**
 * Provides the shared horizontal scroller for library orders and placement strips,
 * and in a box (`DialogSurfaceCtx`) their rows.
 * The modal supplies the order and handles prompt resets and submission.
 */
export function ReorderableCardStrip({
  order,
  onReorder,
  children,
}: {
  order: ObjectId[];
  onReorder: (order: ObjectId[]) => void;
  children: ReactNode;
}) {
  const inBox = useDialogSurface() === "box";
  const scrollRef = useHorizontalScroll<HTMLDivElement>({ drag: false });

  // In rows of three a drag would jump between the lines: the cards' buttons move them.
  if (inBox) {
    return (
      <Reorder.Group as="div" axis="x" values={order} onReorder={onReorder} className={DIALOG_BOX_CARDS}>
        {children}
      </Reorder.Group>
    );
  }

  return (
    <div ref={scrollRef} className="flex min-h-0 flex-1 overflow-x-auto">
      <Reorder.Group
        as="div"
        axis="x"
        values={order}
        onReorder={onReorder}
        layoutScroll
        className="mx-auto flex w-max items-center gap-2 px-1 py-2 lg:gap-3"
      >
        {children}
      </Reorder.Group>
    </div>
  );
}
