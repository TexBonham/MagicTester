import type { ParseKeys, TFunction } from "i18next";

import type { Zone } from "../adapter/types.ts";

const ORDER: readonly Zone[] = ["Library", "Graveyard", "Hand"];
/** What a search is called, by its zones in that order. */
const SEARCH_KEYS: Readonly<Partial<Record<string, ParseKeys<"game">>>> = {
  "Library": "cardChoice.search.title",
  "Graveyard": "cardChoice.search.titleGraveyard",
  "Hand": "cardChoice.search.titleHand",
  "Library,Graveyard": "cardChoice.search.titleLibraryAndGraveyard",
  "Library,Hand": "cardChoice.search.titleLibraryAndHand",
  "Graveyard,Hand": "cardChoice.search.titleGraveyardAndHand",
  "Library,Graveyard,Hand": "cardChoice.search.titleLibraryGraveyardAndHand",
};

/** "Search Library and Graveyard"; `null` where one of the zones has no name here. */
export function searchZonesLabel(zones: readonly Zone[], t: TFunction<"game">): string | null {
  const named = ORDER.filter((zone) => zones.includes(zone));
  const key = named.length === new Set(zones).size ? SEARCH_KEYS[named.join()] : undefined;
  return key === undefined ? null : t(key);
}

/**
 * The zones that each branch of a choice searches, where that is all that tells the branches apart: "search your library
 * and/or graveyard" (CR 608.2d). `null` for every other choice. The engine sends each branch as a whole ability, and
 * leaves the zones out for the library alone.
 */
export function searchZonesOfBranches(branches: readonly unknown[]): Zone[][] | null {
  const searches = branches.map(searchOf);
  const [first] = searches;
  if (!first || !searches.every((search) => search !== null && search.rest === first.rest)) return null;
  return searches.map((search) => search!.zones);
}

function searchOf(branch: unknown): { zones: Zone[]; rest: string } | null {
  const effect = (branch as { effect?: { type?: string; source_zones?: Zone[] } } | null)?.effect;
  if (effect?.type !== "SearchLibrary") return null;
  const { source_zones: zones = ["Library"], ...rest } = effect;
  return { zones, rest: JSON.stringify(rest) };
}
