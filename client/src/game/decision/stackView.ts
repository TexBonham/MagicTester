import type { TFunction } from "i18next";

import type {
  GameObject,
  ObjectId,
  PlayerId,
  StackDisplayGroup,
  StackEntry,
  StackEntryDisplay,
  StackPaidFactView,
} from "../../adapter/types.ts";
import { printingComparison } from "../../services/cardImageLookup.ts";
import { getPlayerDisplayName } from "../../stores/multiplayerStore.ts";
import { formatStackAbilityKind } from "../../utils/formatStackAbilityKind.ts";

/** One drawn place of the stack: an entry, or a group of like entries. */
export interface StackPile {
  /** The entry that is drawn; for a group its representative. */
  entry: StackEntry;
  /** The member of a group that the engine accepts for the choice now open. */
  choiceObjectId?: ObjectId;
  /** All members of a group. */
  groupedObjectIds?: ObjectId[];
  groupCount: number;
}

function ownerArtKey(details: StackEntryDisplay | undefined): string {
  return JSON.stringify(printingComparison(details?.printing, details?.printed_ref));
}

/** A missing details row is missing comparison authority, not an absent printing. */
export function shouldSplitStackGroup(
  group: StackDisplayGroup,
  legalMemberIds: readonly ObjectId[],
  detailsByEntry: Readonly<Record<string, StackEntryDisplay>>,
  showOwnerPrintings: boolean,
): boolean {
  if (legalMemberIds.length >= 2) return true;
  if (!showOwnerPrintings) return false;
  const firstKey = ownerArtKey(detailsByEntry[String(group.member_ids[0])]);
  return group.member_ids.some((id) => {
    const details = detailsByEntry[String(id)];
    return !details || ownerArtKey(details) !== firstKey;
  });
}

/**
 * The stack as it is drawn, in the engine's order (the last resolves next), and for every entry the
 * one that is drawn for it.
 *
 * Engine groups remain authoritative. One display-only split decision governs
 * both the drawn entries and the DOM representatives used by target arcs.
 */
export function stackPiles(
  stack: readonly StackEntry[],
  groups: readonly StackDisplayGroup[],
  detailsByEntry: Readonly<Record<string, StackEntryDisplay>>,
  choiceObjectIds: ReadonlySet<ObjectId>,
  showOwnerPrintings: boolean,
): { piles: StackPile[]; representatives: Map<ObjectId, ObjectId> } {
  const representatives = new Map(stack.map(({ id }) => [id, id] as const));
  if (!groups.some((g) => g.count > 1)) {
    return { piles: stack.map((entry) => ({ entry, groupCount: 1 })), representatives };
  }
  const entryById = new Map(stack.map((e) => [e.id, e] as const));
  const piles: StackPile[] = [];
  for (const group of groups) {
    const legalMemberIds = group.member_ids.filter((id) => choiceObjectIds.has(id));
    const split = shouldSplitStackGroup(group, legalMemberIds, detailsByEntry, showOwnerPrintings);
    for (const memberId of group.member_ids) {
      representatives.set(memberId, split ? memberId : group.representative);
    }
    const representative = entryById.get(group.representative);
    if (!representative) continue;
    if (split) {
      for (const memberId of group.member_ids) {
        const entry = entryById.get(memberId);
        if (entry) piles.push({ entry, groupCount: 1 });
      }
    } else {
      piles.push({
        entry: representative,
        choiceObjectId: legalMemberIds[0],
        groupedObjectIds: group.member_ids,
        groupCount: group.count,
      });
    }
  }
  return { piles, representatives };
}

/** The name a triggered ability carries for its source, which may have left the game by now. */
function triggerSourceName(entry: StackEntry): string | undefined {
  return entry.kind.type === "TriggeredAbility" ? entry.kind.data.source_name : undefined;
}

/**
 * Prefer the engine-pre-resolved source name on triggered abilities (so the
 * display layer doesn't dereference ObjectId -> GameObject -> name itself).
 * Fall back to the objects map for spells/activated entries that don't carry
 * a captured name.
 *
 * There is deliberately NO last-resort literal here. This line used to end in
 * `|| "Unknown"` for the rule-defined sourceless abilities this engine
 * constructs (CR 725.2 monarch, CR 726.2 initiative, CR 728.1 rad counters,
 * and CR 702.179d speed). CR 113.7 defines an ability's source; CR 113.8
 * instead defines its controller. (CR 901.8 separately gives Planechase's
 * planeswalking ability no source.) "Unknown" is game-facing text no rule
 * ever produced, invented by the display layer because the wire carried
 * nothing. The engine names those abilities now, so the invention has nothing
 * left to cover; if a name is ever missing again, an empty label is the honest
 * answer and the engine-side guard is what should fail.
 */
export function stackSourceName(
  entry: StackEntry,
  details: StackEntryDisplay | undefined,
  source: GameObject | undefined,
): string {
  return details?.source_name || triggerSourceName(entry) || source?.name || "";
}

/**
 * What kind of ability an entry is. Localized from the engine's typed `ability_kind`; with none (an
 * older engine), the engine's `kind_label` verbatim. Never parse `kind_label`.
 */
export function stackAbilityLabel(
  entry: StackEntry,
  details: StackEntryDisplay | undefined,
  displaySourceName: string,
  t: TFunction<"game">,
): string {
  if (details?.ability_kind) return formatStackAbilityKind(details.ability_kind, t);
  if (details?.kind_label != null) return details.kind_label;
  if (entry.kind.type === "ActivatedAbility") return t("stack.activated");
  return triggerSourceName(entry)
    ? t("stack.triggeredFrom", { source: displaySourceName })
    : t("stack.triggered");
}

/**
 * The names of an entry's targets. The WASM engine has no lobby names, so a player target arrives
 * as "Player N". Name it the way the controller pill is named (CR 115.1: players are targets too).
 */
export function stackTargetLabels(details: StackEntryDisplay | undefined, viewer: PlayerId): string[] {
  return details?.targets?.map((target) =>
    "Player" in target.target ? getPlayerDisplayName(target.target.Player, viewer) : target.label,
  ) ?? [];
}

/**
 * The engine computes the live controller (CR 112.2 + CR 613.1b); the entry's own is the structural
 * fallback for a row that is missing, not a semantic choice between two engine fields.
 */
export function stackController(entry: StackEntry, details: StackEntryDisplay | undefined): PlayerId {
  return details?.controller ?? entry.controller;
}

/** One thing that was chosen or paid for a spell as it was cast: "X=4", "kicked ×2". */
export function formatPaidFact(fact: StackPaidFactView, t: TFunction<"game">): string {
  switch (fact.type) {
    case "XValue":
      return t("stack.paidXValue", { value: fact.data.value });
    case "ManaSpent":
      return t("stack.paidManaSpent", { amount: fact.data.amount });
    case "ColorsSpent":
      return t("stack.paidColorsSpent", { count: fact.data.distinct });
    case "Kicked":
      return fact.data.count > 1 ? t("stack.paidKickedTimes", { count: fact.data.count }) : t("stack.paidKicked");
    case "AdditionalCostPaid":
      return t("stack.paidAdditionalCost");
    case "CastVariant":
      return fact.data.variant;
    case "Convoked":
      return t("stack.paidConvoked", { count: fact.data.count });
    default:
      return "";
  }
}
