import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { SOLO_EVENTS_KEY } from "../../constants/storage";
import {
  MAX_SOLO_EVENTS,
  SOLO_EVENT_CARDS,
  SOLO_EVENT_KINDS,
  firstEventTurn,
  loadSoloEvents,
  saveSoloEvents,
  toScheduledEvents,
  type SoloEvent,
} from "../soloEvents";

const WIPE: SoloEvent = { kind: "boardWipe", afterTurn: 7, card: "Wrath of God" };
const REMOVAL: SoloEvent = { kind: "removeCommander", afterTurn: 4, card: "Path to Exile" };
const COUNTER: SoloEvent = { kind: "counterCommander", afterTurn: 0, card: "Counterspell" };

beforeEach(() => localStorage.clear());
afterEach(() => vi.restoreAllMocks());

describe("SOLO_EVENT_CARDS", () => {
  it("names the card each kind starts with", () => {
    expect(SOLO_EVENT_CARDS).toEqual({
      boardWipe: "Wrath of God",
      removeCommander: "Swords to Plowshares",
      destroyArtifactOrEnchantment: "Naturalize",
      counterCommander: "Counterspell",
      counterNextSpell: "Counterspell",
      other: "",
    });
  });
});

describe("firstEventTurn", () => {
  it("lets only an event that answers a spell count from the start of the game", () => {
    expect(SOLO_EVENT_KINDS.map((kind) => [kind, firstEventTurn(kind)])).toEqual([
      ["boardWipe", 1],
      ["removeCommander", 1],
      ["destroyArtifactOrEnchantment", 1],
      ["counterCommander", 0],
      ["counterNextSpell", 0],
      ["other", 1],
    ]);
  });
});

describe("toScheduledEvents", () => {
  it("aims a removal at the commander, whatever card is named", () => {
    expect(toScheduledEvents([REMOVAL])).toEqual([{ after_turn: 4, card: "Path to Exile", aim: "Commander" }]);
  });

  it("aims every other kind at the best target, in the order of the list", () => {
    expect(toScheduledEvents([
      WIPE,
      { kind: "destroyArtifactOrEnchantment", afterTurn: 3, card: "Naturalize" },
      { kind: "other", afterTurn: 99, card: "Lava Axe" },
    ])).toStrictEqual([
      { after_turn: 7, card: "Wrath of God", aim: "BestTarget" },
      { after_turn: 3, card: "Naturalize", aim: "BestTarget" },
      { after_turn: 99, card: "Lava Axe", aim: "BestTarget" },
    ]);
  });

  it("has a counterspell answer the commander or the next spell", () => {
    expect(toScheduledEvents([COUNTER, { kind: "counterNextSpell", afterTurn: 3, card: "Negate" }])).toStrictEqual([
      { after_turn: 0, card: "Counterspell", aim: "Commander", timing: "InResponse" },
      { after_turn: 3, card: "Negate", aim: "BestTarget", timing: "InResponse" },
    ]);
  });

  it("drops spaces typed around a name", () => {
    expect(toScheduledEvents([{ ...WIPE, card: " Damnation " }])[0].card).toBe("Damnation");
  });
});

describe("the saved events", () => {
  it("come back as they were", () => {
    saveSoloEvents([WIPE, REMOVAL, COUNTER]);

    expect(loadSoloEvents()).toEqual([WIPE, REMOVAL, COUNTER]);
  });

  it("are none before any was saved, and none after the last was removed", () => {
    expect(loadSoloEvents()).toEqual([]);

    saveSoloEvents([WIPE]);
    saveSoloEvents([]);
    expect(loadSoloEvents()).toEqual([]);
  });

  it.each([
    ["no JSON", "[{"],
    ["no list", JSON.stringify({ 0: WIPE })],
    ["a list of something else", JSON.stringify([null])],
    ["an unknown kind", JSON.stringify([WIPE, { ...REMOVAL, kind: "stealCommander" }])],
    ["the name of an object's own method as its kind", JSON.stringify([{ ...WIPE, kind: "toString" }])],
    ["no card", JSON.stringify([{ kind: "boardWipe", afterTurn: 7 }])],
    ["turn 0", JSON.stringify([{ ...WIPE, afterTurn: 0 }])],
    ["turn 0 for a removal", JSON.stringify([COUNTER, { ...REMOVAL, afterTurn: 0 }])],
    ["a turn before the first", JSON.stringify([{ ...COUNTER, afterTurn: -1 }])],
    ["turn 100", JSON.stringify([{ ...WIPE, afterTurn: 100 }])],
    ["half a turn", JSON.stringify([{ ...WIPE, afterTurn: 2.5 }])],
    ["a turn in words", JSON.stringify([{ ...WIPE, afterTurn: "7" }])],
    ["more rows than the page allows", JSON.stringify(Array.from({ length: MAX_SOLO_EVENTS + 1 }, () => WIPE))],
  ])("are none when they are damaged: %s", (_, stored) => {
    localStorage.setItem(SOLO_EVENTS_KEY, stored);

    expect(loadSoloEvents()).toEqual([]);
  });

  it("cannot be kept without room in the browser, and the page goes on", () => {
    vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => {
      throw new DOMException("full", "QuotaExceededError");
    });

    expect(() => saveSoloEvents([WIPE])).not.toThrow();
  });
});
