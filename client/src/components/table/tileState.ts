import type { AttachTarget, CombatRole, GameObject, ObjectCounterDisplay } from "../../adapter/types.ts";
import { isUnbounded, pillsOf } from "../../hooks/useCounterDisplay.ts";
import { isCreature, isLand, isPhasedOut } from "./tableRows.ts";

/** One thing that a card says about its state. The words are in `useTileWords`. */
export type TileState =
  | { type: "tapped" | "justArrived" | "phasedOut" | "loyalty" | "commander" | "ready" }
  /** It is neither tapped nor new, and yet can't be declared. */
  | { type: "cant"; role: CombatRole }
  /** It is attached to this card or player. */
  | { type: "on"; host: AttachTarget }
  | { type: "damage" | "attached"; count: number }
  | { type: "counters"; count: number | "∞" };

/** What the engine says of a creature's next attack or block: `unknown` for one of the player's while it says nothing. */
export type CombatStanding =
  | { type: "opponent" }
  | { type: "unknown" }
  | { type: "own"; role: CombatRole; ready: boolean };

export interface TileFacts {
  standing: CombatStanding;
  counters: ObjectCounterDisplay;
  /** It attacks or blocks already, or is picked to. */
  fighting: boolean;
}

/**
 * All that a card says about its state. The tile has room for the first; the button's name and the preview say all of it.
 */
export function tileStates(card: GameObject, { standing, counters, fighting }: TileFacts): TileState[] {
  const states: TileState[] = [];
  const creature = isCreature(card), out = isPhasedOut(card);
  // From the end of the player's attack on, a new creature is as good as any other: it can block.
  const isNew = creature && card.has_summoning_sickness === true
    && (standing.type === "unknown" || (standing.type === "own" && standing.role === "Attack"));

  if (card.tapped) states.push({ type: "tapped" });
  if (isNew) states.push({ type: "justArrived" });
  if (creature && standing.type === "own" && !standing.ready && !card.tapped && !isNew && !out && !fighting) {
    states.push({ type: "cant", role: standing.role });
  }
  if (out) states.push({ type: "phasedOut" });
  if (card.attached_to) states.push({ type: "on", host: card.attached_to });
  if (card.damage_marked > 0) states.push({ type: "damage", count: card.damage_marked });
  const pills = pillsOf(counters);
  if (pills.length > 0) {
    states.push({ type: "counters", count: pills.some(isUnbounded) ? "∞" : pills.reduce((sum, { count }) => sum + count, 0) });
  }
  if (card.attachments.length > 0) states.push({ type: "attached", count: card.attachments.length });
  if (card.loyalty != null) states.push({ type: "loyalty" });
  if (card.is_commander) states.push({ type: "commander" });
  if (!creature && !card.tapped && !out && isTappedForUse(card)) states.push({ type: "ready" });
  return states;
}

/** "Ready" is the opposite of "Tapped", so only the kinds of cards say it that one taps to use them. */
function isTappedForUse(card: GameObject): boolean {
  return isLand(card) || card.card_types.core_types.includes("Artifact");
}

/** Power and toughness, or a planeswalker's loyalty. Empty for every other card. */
export function numbersOf({ power, toughness, loyalty }: GameObject, counters: ObjectCounterDisplay = {}): string {
  if (power != null && toughness != null) return `${power}/${toughness}`;
  if (loyalty == null) return "";
  return isUnbounded(counters.loyalty) ? "∞" : String(loyalty);
}
