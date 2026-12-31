import { describe, expect, it } from "vitest";

import type { Zone } from "../../adapter/types.ts";
import i18n from "../../i18n";
import { searchZonesLabel, searchZonesOfBranches } from "../searchZones.ts";

/** As the engine sends an option: a whole ability, whose zones are left out for the library alone. */
const search = (source_zones?: Zone[], more: object = {}) => ({
  kind: "Spell", effect: { type: "SearchLibrary", filter: { type: "Typed" }, count: 1, ...(source_zones && { source_zones }), ...more },
});
const t = i18n.getFixedT("en", "game");

describe("searchZonesOfBranches", () => {
  it("reads the zones of each option, the library where none is named", () => {
    expect(searchZonesOfBranches([search(["Library", "Graveyard"]), search(), search(["Graveyard"])]))
      .toEqual([["Library", "Graveyard"], ["Library"], ["Graveyard"]]);
  });

  it.each([
    ["options that do something else", [{ kind: "Spell", effect: { type: "Draw", count: 1 } }, search()]],
    ["searches that differ in more than the zones", [search(["Library"]), search(["Graveyard"], { count: 2 })]],
    ["options without an effect", [{}, {}]],
    ["no options", []],
  ])("knows no zones for %s", (_what, branches) => {
    expect(searchZonesOfBranches(branches)).toBeNull();
  });
});

describe("searchZonesLabel", () => {
  it.each<[Zone[], string]>([
    [["Library"], "Search Library"],
    [["Graveyard"], "Search Graveyard"],
    [["Hand"], "Search Hand"],
    [["Library", "Graveyard"], "Search Library and Graveyard"],
    // As the card lists them: the words keep their order.
    [["Graveyard", "Library"], "Search Library and Graveyard"],
    [["Hand", "Library"], "Search Library and Hand"],
    [["Graveyard", "Hand"], "Search Graveyard and Hand"],
    [["Graveyard", "Hand", "Library"], "Search Library, Graveyard, and Hand"],
  ])("names %j", (zones, label) => {
    expect(searchZonesLabel(zones, t)).toBe(label);
  });

  it("has no name for a zone it doesn't know, and none for no zone", () => {
    expect(searchZonesLabel(["Library", "Exile"], t)).toBeNull();
    expect(searchZonesLabel([], t)).toBeNull();
  });
});
