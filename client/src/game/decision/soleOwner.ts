import { useCallback, useLayoutEffect, useState } from "react";

/** The mounted owner of each hook that must have only one. */
const owners = new Map<string, symbol>();

/**
 * For a hook whose effects write to a shared store and so must run once. A second mount throws in
 * development. One view may take another's place in a single commit: the function returned here then
 * tells the leaving one, from the cleanup of a `useEffect`, that what it kept in the store goes on.
 *
 * Under StrictMode, in development, this does not hold: React runs the cleanups of a component that
 * it has just mounted, at which time nobody has taken over, so what the store holds is cleared.
 */
export function useSoleOwner(hook: string): () => boolean {
  const [self] = useState(() => Symbol(hook));
  useLayoutEffect(() => {
    if (import.meta.env.DEV && owners.has(hook)) {
      throw new Error(`${hook} is mounted twice, but what it writes to the stores has one owner. Mount it once and pass its result on.`);
    }
    owners.set(hook, self);
    return () => {
      if (owners.get(hook) === self) owners.delete(hook);
    };
  }, [hook, self]);
  return useCallback(() => owners.has(hook) && owners.get(hook) !== self, [hook, self]);
}
