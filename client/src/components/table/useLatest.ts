import { useCallback, useLayoutEffect, useRef } from "react";

/** One function for as long as the component lives, which does what the one that was given last would do. */
export function useLatest<Args extends unknown[]>(act: (...args: Args) => void): (...args: Args) => void {
  const latest = useRef(act);
  useLayoutEffect(() => { latest.current = act; });
  return useCallback((...args) => latest.current(...args), []);
}
