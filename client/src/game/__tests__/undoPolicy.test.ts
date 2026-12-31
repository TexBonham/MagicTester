import { describe, expect, it } from "vitest";

import type { GameEvent, GameObject, GameState, PlayerActionKind } from "../../adapter/types";
import { MAX_UNDO_HISTORY } from "../../constants/game";
import { gameObjectFactory } from "../../test/factories/gameObjectFactory";
import { gameStateFactory } from "../../test/factories/gameStateFactory";
import { isLibraryLook, isUndoable, sawHiddenCards, undoLimit } from "../undoPolicy";

describe("isUndoable", () => {
  it.each(["CastSpell", "PlayLand", "MulliganDecision", "TapLandForMana", "ChooseTarget", "SetAutoPass", "PassTurnInteraction"])(
    "takes back %s in solo practice only",
    (type) => {
      expect(isUndoable(type, true)).toBe(true);
      expect(isUndoable(type, false)).toBe(false);
    },
  );

  it.each(["PassPriority", "DeclareAttackers", "DeclareBlockers", "ActivateAbility"])(
    "takes back %s in every game",
    (type) => {
      expect(isUndoable(type, true)).toBe(true);
      expect(isUndoable(type, false)).toBe(true);
    },
  );

  it.each(["Concede", "Debug", "GrantDebugPermission", "RevokeDebugPermission"])("never takes back %s", (type) => {
    expect(isUndoable(type, true)).toBe(false);
    expect(isUndoable(type, false)).toBe(false);
  });

  // The app sends most of these itself, and again on every board an undo restores.
  it.each([
    "SetPhaseStops",
    "SetPriorityPassingMode",
    "UnAction",
    "CancelAutoPass",
    "SetPriorityYield",
    "SetMayTriggerAutoChoice",
    "SetReplacementAutoChoice",
    "SetTriggerOrderTemplate",
    "SetLoopRecordingKey",
    "ReorderHand",
    "SayPhrase",
    "CancelCast",
  ])("does not count %s as a play", (type) => {
    expect(isUndoable(type, true)).toBe(false);
  });
});

describe("undoLimit", () => {
  it("keeps 20 plays in solo practice and 5 elsewhere", () => {
    expect(undoLimit(true)).toBe(20);
    expect(undoLimit(false)).toBe(5);
    expect(undoLimit(false)).toBe(MAX_UNDO_HISTORY);
  });
});

const BEARS = 1;
const TOP_CARD = 20;
const NEXT_CARD = 21;

/** A board as the engine shows it to the player: a library card it hides has no visible identity. */
function board(cards: { hand?: number[]; battlefield?: number[]; library: number[]; seen?: number[] }): GameState {
  const { hand = [], battlefield = [], library, seen = [] } = cards;
  const card = (id: number, zone: GameObject["zone"], visible: boolean) =>
    gameObjectFactory.withId(id).build({ zone, display_visible_to_viewer: visible });
  return gameStateFactory
    .withPlayers({ id: 0, hand, library }, 1)
    .withObjects(
      ...hand.map((id) => card(id, "Hand", true)),
      ...battlefield.map((id) => card(id, "Battlefield", true)),
      ...library.map((id) => card(id, "Library", seen.includes(id))),
    )
    .build();
}

describe("sawHiddenCards", () => {
  const before = board({ hand: [BEARS], library: [TOP_CARD, NEXT_CARD] });

  it("is true after a draw", () => {
    expect(sawHiddenCards(board({ hand: [BEARS, TOP_CARD], library: [NEXT_CARD] }), before)).toBe(true);
  });

  it("is false after a vanilla creature", () => {
    expect(sawHiddenCards(board({ battlefield: [BEARS], library: [TOP_CARD, NEXT_CARD] }), before)).toBe(false);
  });

  it("is true after a look that leaves the library as it was, such as a scry that keeps the card on top", () => {
    const scried = board({ hand: [BEARS], library: [TOP_CARD, NEXT_CARD], seen: [TOP_CARD] });
    expect(sawHiddenCards(scried, before)).toBe(true);
  });

  it("is true when the library is the same size but the cards moved, as after a mulligan", () => {
    expect(sawHiddenCards(board({ hand: [TOP_CARD], library: [NEXT_CARD, BEARS] }), before)).toBe(true);
  });

  it("is false for a card the player already knew on the restored board", () => {
    const known = board({ hand: [BEARS], library: [TOP_CARD, NEXT_CARD], seen: [TOP_CARD] });
    expect(sawHiddenCards(board({ battlefield: [BEARS], library: [TOP_CARD, NEXT_CARD], seen: [TOP_CARD] }), known)).toBe(false);
  });

  it("is false when only an opponent's library changed", () => {
    const opponentDrew = board({ hand: [BEARS], library: [TOP_CARD, NEXT_CARD] });
    opponentDrew.players[1].library = [99];
    expect(sawHiddenCards(opponentDrew, before)).toBe(false);
  });
});

describe("isLibraryLook", () => {
  const performed = (action: PlayerActionKind, player_id = 0): GameEvent => ({
    type: "PlayerPerformedAction",
    data: { player_id, action },
  });

  it.each(["SearchedLibrary", "Scry", "Surveil"] as const)("is true when the player did a %s", (action) => {
    expect(isLibraryLook(performed(action))).toBe(true);
  });

  it("is false for a shuffle, another player's search and other events", () => {
    expect(isLibraryLook(performed("ShuffledLibrary"))).toBe(false);
    expect(isLibraryLook(performed("SearchedLibrary", 1))).toBe(false);
    expect(isLibraryLook({ type: "GameStarted" })).toBe(false);
  });
});
