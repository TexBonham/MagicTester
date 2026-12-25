import type { GameObject, GameState, PlayerId } from "../adapter/types.ts";
import { cardImageLookup, ownerPrintedRefOf, printingComparison } from "../services/cardImageLookup.ts";

export interface GroupedEmblem {
  description: string;
  sourceName: string | null;
  /**
   * EVERY emblem in the group, in command-zone order — never a lone
   * representative plus a tally.
   *
   * CR 114.1: an emblem is a marker representing its OWN object; CR 114.4: its
   * abilities function in the command zone. `legalActionsByObject` is keyed by
   * exact object id, so a group that remembered only a representative could ask
   * the activation authority about one id while the engine had published the
   * legal action against a sibling — the chip rendered inert and the action was
   * unreachable. The stack is a DISPLAY grouping; activation identity stays
   * per-object. `.length` is the display count.
   */
  members: GameObject[];
}

/** The emblems that a player controls, in command-zone order. */
export function emblemsOf(gameState: GameState | null, playerId: PlayerId): GameObject[] {
  return (gameState?.command_zone ?? [])
    .map((id) => gameState!.objects[id])
    .filter((obj): obj is GameObject => obj != null && obj.is_emblem === true && obj.controller === playerId);
}

/** The emblem's granted rules text ("what it does"). The engine attaches it to
 *  the produced ability definition's `description` — a static for static
 *  emblems, the first trigger for triggered emblems, and the activated ability
 *  for activatable emblems (the Momir Basic `{X}, Discard a card: …` emblem,
 *  CR 114.4) — so pull from all three definition lists. Empty when no text is
 *  available. */
export function emblemText(emblem: GameObject): string {
  const descriptionsOf = (defs: unknown[] | undefined): string[] =>
    ((defs as Array<{ description?: string }> | undefined) ?? [])
      .map((def) => def.description)
      .filter((desc): desc is string => Boolean(desc));

  return [
    ...descriptionsOf(emblem.static_definitions),
    ...descriptionsOf(emblem.trigger_definitions),
    ...descriptionsOf(emblem.abilities),
  ].join("; ");
}

/** Display grouping only; source printing participates exactly when enabled. */
export function groupEmblems(
  emblems: readonly GameObject[],
  fallback: string,
  showOwnerPrintings: boolean,
): GroupedEmblem[] {
  const byKey = new Map<string, GroupedEmblem>();
  for (const emblem of emblems) {
    const desc = emblemText(emblem) || fallback;
    const sourceName = emblem.emblem_source?.name ?? null;
    const legacyKey = `${sourceName ?? ""}|${desc}`;
    let key = legacyKey;
    if (showOwnerPrintings) {
      const lookup = cardImageLookup(emblem);
      const p = lookup.ownerPrinting;
      const ref = ownerPrintedRefOf(lookup);
      const ownerArtKey = printingComparison(p, ref);
      key = JSON.stringify([legacyKey, ownerArtKey]);
    }
    const existing = byKey.get(key);
    if (existing) {
      // Activation remains reachable on every member, not just the image representative.
      existing.members.push(emblem);
    } else {
      byKey.set(key, { description: desc, sourceName, members: [emblem] });
    }
  }
  return [...byKey.values()];
}
