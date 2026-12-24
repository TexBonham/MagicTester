import { useCallback, useState } from "react";

import type { ObjectId } from "../../adapter/types.ts";
import { splitPiles } from "../../game/board/combatPiles.ts";
import type { GroupedPermanent } from "../../viewmodel/battlefieldProps.ts";
import { useTableMarks } from "./tableMarks.ts";

/** The pile whose question "How many?" is open. */
export interface Asking {
  ids: ReadonlySet<ObjectId>;
  toggle(ids: readonly ObjectId[]): void;
  close(): void;
}

const NONE: ReadonlySet<ObjectId> = new Set();

/**
 * Piles of equal cards, split where their cards are aimed at, attack or block differently. The pile that asks "How many?"
 * stays one pile until the question is closed, whatever its cards are sent to do in the meantime.
 */
export function useSplitPiles(): { split: (piles: readonly GroupedPermanent[]) => GroupedPermanent[]; asking: Asking } {
  const { partOf } = useTableMarks();
  const [ids, setIds] = useState(NONE);
  const toggle = useCallback((pile: readonly ObjectId[]) =>
    setIds((open) => (pile.some((id) => open.has(id)) ? NONE : new Set(pile))), []);
  const close = useCallback(() => setIds(NONE), []);
  const split = useCallback(
    (piles: readonly GroupedPermanent[]) => splitPiles(piles, (id) => (ids.has(id) ? "asking" : partOf(id))),
    [ids, partOf],
  );
  return { split, asking: { ids, toggle, close } };
}

/** Keys that stay with a pile while its front card changes, so that it is drawn on, and not anew, when a card leaves it. */
export function pileKeys(piles: readonly GroupedPermanent[]): string[] {
  const seen = new Map<string, number>();
  return piles.map(({ name }) => {
    const nth = seen.get(name) ?? 0;
    seen.set(name, nth + 1);
    return `${name}#${nth}`;
  });
}
