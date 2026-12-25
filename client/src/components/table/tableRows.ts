import type { AttachTarget, CombatReadyView, GameObject, GameState, ObjectCounterDisplay, ObjectId, PlayerId } from "../../adapter/types.ts";
import { splitPiles } from "../../game/board/combatPiles.ts";
import { groupByName, type GroupedPermanent } from "../../viewmodel/battlefieldProps.ts";
import { toCardProps } from "../../viewmodel/cardProps.ts";
import { emblemsOf, groupEmblems } from "../../viewmodel/emblems.ts";

/** A player's permanents in the order in which they came, and what else decides which of them are equal. */
export interface BoardView {
  permanents: readonly GameObject[];
  ringBearers: ReadonlySet<ObjectId>;
  unbounded: ReadonlySet<ObjectId>;
  counterDisplay: Record<string, ObjectCounterDisplay> | undefined;
}

export function boardView(gameState: GameState | null, playerId: PlayerId): BoardView {
  return {
    permanents: (gameState?.battlefield ?? [])
      .map((id) => gameState!.objects[id])
      .filter((object) => object?.controller === playerId),
    ringBearers: new Set(Object.values(gameState?.ring_bearer ?? {}).filter((id) => id != null)),
    unbounded: new Set(gameState?.derived?.unbounded_pile ?? []),
    counterDisplay: gameState?.derived?.counter_display,
  };
}

export const isLand = (object: GameObject) => object.card_types.core_types.includes("Land");
export const isCreature = (object: GameObject) => object.card_types.core_types.includes("Creature");
const isPlaneswalker = (object: GameObject) => object.card_types.core_types.includes("Planeswalker");
export const isPhasedOut = (object: GameObject) => object.phase_status?.status === "PhasedOut";

/** `objects` with the lowest rank first, and otherwise in their order. */
function ranked(objects: readonly GameObject[], rank: (object: GameObject) => number): GameObject[] {
  return [...new Set(objects.map(rank))].sort((a, b) => a - b).flatMap((at) => objects.filter((object) => rank(object) === at));
}

/** Whether it shows that a creature is new. It does until the player's attack is over: a new creature can block. */
export type Arrivals = "shown" | "hidden";

const hostKey = (host: AttachTarget | null) => (host ? `${host.type} ${host.data}` : "");

/** What tells two equal cards apart is never their picture: the basic lands of a deck get several by themselves. */
const BY_PRINTING = false;

/** Equal cards as piles. Cards that are phased out are never in one pile with others, nor are cards on different hosts. */
export function pilesOf(view: BoardView, objects: readonly GameObject[], arrivals: Arrivals): GroupedPermanent[] {
  // The engine says it of every card that came this turn. Only for a creature does it make a difference.
  const alike = objects.map((object) =>
    arrivals === "shown" && isCreature(object) ? object : { ...object, has_summoning_sickness: false });
  const piles = [false, true].flatMap((out) => groupByName(
    alike.filter((object) => isPhasedOut(object) === out),
    view.ringBearers, view.unbounded, view.counterDisplay, BY_PRINTING,
  ));
  const hosts = new Map(objects.map(({ id, attached_to }) => [id, hostKey(attached_to)]));
  return splitPiles(piles, (id) => hosts.get(id) ?? "");
}

export interface TableRows {
  /** The creatures that the engine says can attack, or block. */
  ready: GroupedPermanent[];
  /** Every other creature: all of them while the engine says nothing. */
  waiting: GroupedPermanent[];
  /** What is neither a creature nor a land, attached cards included. */
  others: GroupedPermanent[];
  lands: GroupedPermanent[];
  /** How many of the lands are neither tapped nor phased out. */
  readyLands: number;
}

const landRank = (land: GameObject) => (isPhasedOut(land) ? 2 : land.tapped ? 1 : 0);

/** The player's permanents in the four rows of the table. A row is filled before its piles are made. */
export function tableRows(view: BoardView, combatReady: CombatReadyView | undefined): TableRows {
  const isReady = new Set(combatReady?.creatures);
  const arrivals: Arrivals = combatReady?.role === "Block" ? "hidden" : "shown";
  const creatures = ranked(view.permanents.filter(isCreature), (creature) => (creature.is_commander ? 0 : creature.tapped ? 2 : 1));
  const rest = view.permanents.filter((object) => !isCreature(object));
  const lands = rest.filter(isLand);
  const pile = (objects: readonly GameObject[]) => pilesOf(view, objects, arrivals);
  return {
    ready: pile(creatures.filter(({ id }) => isReady.has(id))),
    waiting: pile(creatures.filter(({ id }) => !isReady.has(id))),
    others: pile(ranked(rest.filter((object) => !isLand(object)), (object) => (isPlaneswalker(object) ? 0 : 1))),
    lands: pile(ranked(lands, landRank)),
    readyLands: lands.filter((land) => landRank(land) === 0).length,
  };
}

export const cardsIn = (piles: readonly GroupedPermanent[]) => piles.reduce((sum, pile) => sum + pile.count, 0);

/** A player's emblems as piles of equal ones, for the row of the other permanents. */
export function emblemPiles(gameState: GameState | null, playerId: PlayerId): GroupedPermanent[] {
  return groupEmblems(emblemsOf(gameState, playerId), "", false).map(({ sourceName, members }) => ({
    name: `Emblem ${sourceName ?? ""}`,
    ids: members.map(({ id }) => id),
    count: members.length,
    representative: toCardProps(members[0]),
    isUnboundedPile: false,
  }));
}
