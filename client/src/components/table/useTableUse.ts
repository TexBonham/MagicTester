import { useCallback, useMemo, type MouseEvent } from "react";

import type { ObjectId, WaitingFor } from "../../adapter/types.ts";
import { usePermanentActivation } from "../../game/board/usePermanentActivation.ts";
import { usePilePicker, type PileCount, type PilePick } from "../../game/board/usePilePicker.ts";
import { useGameStore } from "../../stores/gameStore.ts";
import { useUiStore } from "../../stores/uiStore.ts";
import type { BlockTargetStack } from "../../utils/combat.ts";
import { useBoardInteractionState } from "../board/BoardInteractionContext.tsx";
import { useTableMarks, type AttackAim } from "./tableMarks.ts";
import { showCard } from "./useCardPointing.ts";

/** What the player is offered with a card, for its edge and its name. `undo` takes back a tap for mana. */
export type TileOffer = "choose" | "use" | "undo" | null;

export interface TableUse {
  offer: TileOffer;
  /** How many cards of the pile are picked for the open choice. */
  chosen: number;
  /** What the pile's number asks: one count, or one for each stack of attackers that differ for the picked blocker. */
  counts: readonly TileCount[];
  press(event: MouseEvent): void;
}

export type TileCount = PileCount & { stack?: BlockTargetStack };

const NO_COUNTS: readonly TileCount[] = [];

/** What a click on a pile does, and on its number. Reads the enclosing `TableBoard`. */
export function useTableUse(ids: readonly ObjectId[]): TableUse {
  const front = ids[0];
  const { aim, attacksNothing } = useTableMarks();
  const aimAttackers = useUiStore((s) => s.aimAttackers);
  const { activatableObjectIds, blockableAttackerIds } = useBoardInteractionState();
  const pick = usePilePicker(ids);
  const attack = usePileAttack(pick, aim);
  const sendAll = useCallback(() => {
    // Without a target nothing can be sent on, only taken back: one can't attack what is aimed at, or nothing at all.
    const idle = ids.filter(attacksNothing);
    if (idle.length > 0) aimAttackers(idle, null);
    else if (attack) attack.commit(attack.picked < attack.max ? attack.max : 0);
  }, [aimAttackers, attack, attacksNothing, ids]);
  const { can, actsThrough, activate } = usePermanentActivation(front, { pileIds: ids, onAttack: sendAll, nextClick: "nextMember" });
  const prompt = useGameStore((s) => s.waitingFor?.type);

  const several = pick?.asks === "count" && pick.mode !== "attackers" ? pick : null;
  const counts = useMemo(() => {
    if (attack) return attack.max > 0 ? [attack] : NO_COUNTS;
    if (several) return [several];
    return pick?.asks === "stacks" ? pick.stacks.map((stack) => ({ ...stack, stack })) : NO_COUNTS;
  }, [attack, pick, several]);

  const moreThanMana = activatableObjectIds.has(actsThrough);
  const offer = ((): TileOffer => {
    if (several) return several.picked < several.max || several.picked > 0 ? "choose" : null;
    switch (can) {
      case "choose":
      case "target":
        return "choose";
      // Said of the attackers that the picked creature could block. Who can block at all, the row says.
      case "block":
        return blockableAttackerIds.has(actsThrough) ? "choose" : null;
      case "use":
        return needsMark(prompt, moreThanMana) ? "use" : null;
      case "untap":
        return "undo";
      case "attack":
      case null:
        return null;
    }
  })();

  return {
    offer,
    chosen: several?.picked ?? 0,
    counts,
    press: (event) => {
      if (isRestOfDoubleClick(event, can === "untap" || (can === "use" && !moreThanMana) ? can : null)) return;
      if (useUiStore.getState().debugInteractionMode) activate(event);
      else if (several) several.commit(oneMore(several, several.eligibleIds.length));
      else if (can) activate(event);
      else showCard(front);
    },
  };
}

/** Tapping for mana is possible nearly always, and "Ready" says it. It is marked where a payment asks for it. */
function needsMark(prompt: WaitingFor["type"] | undefined, moreThanMana: boolean): boolean {
  return moreThanMana || prompt !== "Priority";
}

/** Each click takes one more. A second click gives a single card back; a pile gives back through its number. */
function oneMore({ picked, max }: PileCount, cards: number): number {
  if (picked < max) return picked + 1;
  return cards === 1 ? 0 : picked;
}

/** How many of a pile attack what the player aims at, while the player declares an attack. */
function usePileAttack(pick: PilePick | null, aim: AttackAim | null): PileCount | null {
  const aimAttackers = useUiStore((s) => s.aimAttackers);
  const eligibleIds = pick?.mode === "attackers" ? pick.eligibleIds : null;
  return useMemo(() => {
    if (!eligibleIds || !aim) return null;
    const able = eligibleIds.filter(aim.reaches);
    const sent = able.filter(aim.gets);
    const inTurn = [...sent, ...able.filter((id) => !aim.gets(id))];
    return {
      picked: sent.length,
      max: able.length,
      commit: (count) => {
        aimAttackers(sent.slice(count), null);
        aimAttackers(inTurn.slice(0, count), aim.target);
      },
    };
  }, [aim, aimAttackers, eligibleIds]);
}

let lastUsed: { on: EventTarget; mana: ManaUse | null } | null = null;
type ManaUse = "use" | "untap";

/**
 * Whether this click only ends a double click, which uses a card once: without this it would sacrifice two of a pile, or
 * send an attacker and take it back. Mana goes on click by click, as fast as they come, for as long as they do the same
 * on the same pile: the last land is not untapped again.
 */
function isRestOfDoubleClick({ currentTarget, detail }: MouseEvent, mana: ManaUse | null): boolean {
  if (detail > 1 && !(mana !== null && lastUsed?.on === currentTarget && lastUsed.mana === mana)) return true;
  lastUsed = { on: currentTarget, mana };
  return false;
}
