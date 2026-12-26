import { useEffect, useState } from "react";

/** Whether something has been going on for `ms`: what is over sooner isn't worth a word. */
export function useLasting(goesOn: boolean, ms: number): boolean {
  const [lasted, setLasted] = useState(false);
  useEffect(() => {
    if (!goesOn) return;
    const timer = setTimeout(() => setLasted(true), ms);
    return () => {
      clearTimeout(timer);
      setLasted(false);
    };
  }, [goesOn, ms]);
  return goesOn && lasted;
}
