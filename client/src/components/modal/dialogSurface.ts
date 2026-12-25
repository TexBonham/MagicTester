import { createContext, useContext } from "react";

/**
 * Where a prompt is drawn:
 * - `overlay`: over the board, in a window of its own that can be moved aside.
 * - `box`: in place, as the content of whatever holds it. It fills the width, is as high as it needs
 *   to be, and scrolls inside when the holder leaves it less. The holder is a flex column, or has a
 *   height of its own.
 */
export type DialogSurface = "overlay" | "box";

export const DialogSurfaceCtx = createContext<DialogSurface>("overlay");

/** The cards of a choice in a box: rows of three, sized to its width (index.css). For the element that holds the cards. */
export const DIALOG_BOX_CARDS = "dialog-box-cards dialog-box-card-rows";

export function useDialogSurface(): DialogSurface {
  return useContext(DialogSurfaceCtx);
}
