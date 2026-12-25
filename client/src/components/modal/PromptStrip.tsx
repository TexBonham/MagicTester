import { AnimatePresence, motion } from "framer-motion";
import { createContext, useContext, useId, type ReactNode } from "react";

import { BoxFrame } from "./BoxFrame.tsx";
import { DialogBoxHeader } from "./DialogShell.tsx";
import { useDialogSurface } from "./dialogSurface.ts";

/** The id of the prompt's title, by which its box is named. */
const TitleIdCtx = createContext<string | undefined>(undefined);

interface PromptStripProps {
  /** The strip across the bottom of the board that holds the panel. */
  stripClassName: string;
  panelClassName: string;
  /** Whether the panel slides in from below or stands there at once. */
  entrance?: "slide" | "none";
  children: ReactNode;
}

/**
 * A small prompt at the bottom of the board, over the hand, so that the permanents it asks to tap
 * stay in reach; or the content of a box (`DialogSurfaceCtx`), whose ground, edge and gutter it uses.
 */
export function PromptStrip({ stripClassName, panelClassName, entrance = "slide", children }: PromptStripProps) {
  const titleId = useId();
  if (useDialogSurface() === "box") {
    // A dialog like the other prompts in a box, so that useKeyboardShortcuts leaves Enter and Space
    // to a focused answer.
    return (
      <BoxFrame>
        <div
          role="dialog"
          aria-labelledby={titleId}
          className="flex max-h-full min-h-0 w-full flex-col overflow-y-auto overflow-x-hidden thin-scrollbar [&>p]:text-left"
        >
          <TitleIdCtx value={titleId}>{children}</TitleIdCtx>
        </div>
      </BoxFrame>
    );
  }
  const panel = <div className={panelClassName}>{children}</div>;
  if (entrance === "none") return <div className={stripClassName}>{panel}</div>;
  return (
    <AnimatePresence>
      <motion.div
        className={stripClassName}
        initial={{ y: 80, opacity: 0 }}
        animate={{ y: 0, opacity: 1 }}
        exit={{ y: 80, opacity: 0 }}
        transition={{ duration: 0.25 }}
      >
        {panel}
      </motion.div>
    </AnimatePresence>
  );
}

export function PromptTitle({ children }: { children: ReactNode }) {
  const titleId = useContext(TitleIdCtx);
  if (useDialogSurface() === "box") {
    return <div className="mb-3"><DialogBoxHeader title={children} titleId={titleId} /></div>;
  }
  return <h3 className="mb-3 text-center text-sm font-semibold text-gray-300">{children}</h3>;
}

/** The buttons that answer the prompt: side by side, and in a box of one size, as wide as it is. */
export function PromptActions({ children }: { children: ReactNode }) {
  return (
    <div className="flex justify-center gap-3 in-dialog-box:gap-2 in-dialog-box:[&>button]:min-h-12 in-dialog-box:[&>button]:flex-1 in-dialog-box:[&>button]:text-base">
      {children}
    </div>
  );
}
