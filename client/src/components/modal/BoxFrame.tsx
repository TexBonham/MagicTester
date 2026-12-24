import { PresenceContext } from "framer-motion";
import type { ContextType, ReactNode } from "react";

/** `initial: false` leaves out the state that an entrance starts from; nothing waits for an exit. */
const STANDS_AT_ONCE: ContextType<typeof PresenceContext> = {
  id: "dialog-box", isPresent: true, initial: false, register: () => () => {},
};

/** Around the content of a prompt in a box (`DialogSurfaceCtx`): what moves in elsewhere stands there at once. */
export function BoxFrame({ children }: { children: ReactNode }) {
  return <PresenceContext value={STANDS_AT_ONCE}>{children}</PresenceContext>;
}
