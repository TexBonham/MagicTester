import { AnimatePresence, motion } from "framer-motion";
import type { ReactNode } from "react";

import { BoxFrame } from "./BoxFrame.tsx";
import { DialogBoxHeader } from "./DialogShell.tsx";
import { useDialogSurface } from "./dialogSurface.ts";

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
  if (useDialogSurface() === "box") {
    return (
      <BoxFrame>
        <div className="flex max-h-full min-h-0 w-full flex-col overflow-y-auto overflow-x-hidden thin-scrollbar [&>p]:text-left">{children}</div>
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
  if (useDialogSurface() === "box") {
    return <div className="mb-3"><DialogBoxHeader title={children} /></div>;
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
