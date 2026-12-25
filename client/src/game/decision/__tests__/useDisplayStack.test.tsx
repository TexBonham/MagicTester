import { act, renderHook, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { StackEntry, StackEntryDisplay, WaitingFor } from "../../../adapter/types.ts";
import type * as EngineRuntime from "../../../services/engineRuntime.ts";
import type { LocalizedFace } from "../../../services/engineRuntime.ts";
import { useMultiplayerStore } from "../../../stores/multiplayerStore.ts";
import { usePreferencesStore } from "../../../stores/preferencesStore.ts";
import {
  buildGameState,
  buildStackEntry,
  targetSelectionWaitingForFactory,
} from "../../../test/factories/gameStateFactory.ts";
import { buildGameObject, buildObjectMap } from "../../../test/factories/gameObjectFactory.ts";
import { setGameStoreForTest } from "../../../test/helpers/gameStoreHelpers.ts";
import { useDisplayStack } from "../useDisplayStack.ts";

const GERMAN: Record<string, LocalizedFace> = { "swords to plowshares": { name: "Schwerter zu Pflugscharen" } };
vi.mock("../../../services/engineRuntime.ts", async (original) => ({
  ...await original<typeof EngineRuntime>(),
  ensureCardLocale: async () => new Map(Object.entries(GERMAN)),
}));

function trigger(id: number, sourceId: number, description?: string): StackEntry {
  return buildStackEntry({
    id, source_id: sourceId, controller: 0,
    kind: {
      type: "TriggeredAbility",
      data: { source_id: sourceId, source_name: "Scute Swarm", ability: { targets: [] }, description },
    },
  });
}

function choosing(player: number, ...legal: number[]): WaitingFor {
  return targetSelectionWaitingForFactory.forPlayer(player).withData({
    selection: { current_slot: 0, current_legal_targets: legal.map((id) => ({ Object: id })) },
  }).build();
}

function showStack(
  stack: StackEntry[],
  derived: {
    details?: Record<string, StackEntryDisplay>;
    groups?: { representative: number; count: number; member_ids: number[] }[];
  } = {},
  waitingFor?: WaitingFor,
) {
  setGameStoreForTest({
    gameState: buildGameState({
      stack,
      objects: buildObjectMap(buildGameObject({ id: 500, name: "Omnath, Locus of Mana" })),
      derived: { stack_entry_details: derived.details, stack_display_groups: derived.groups },
      ...(waitingFor ? { waiting_for: waitingFor } : {}),
    }),
    gameMode: "ai",
  });
  return renderHook(() => useDisplayStack()).result;
}

describe("useDisplayStack", () => {
  beforeEach(() => {
    act(() => {
      usePreferencesStore.setState({ language: "en", showOwnerPrintings: false });
      useMultiplayerStore.setState({ playerNames: new Map(), isSpectator: false });
    });
  });
  afterEach(() => {
    act(() => usePreferencesStore.setState({ language: "en" }));
  });

  it("is empty without a game and without a stack", () => {
    act(() => setGameStoreForTest({ gameState: undefined }));
    expect(showStack([]).current).toEqual([]);
  });

  it("lists what resolves next first, with who, what and at what", () => {
    const list = showStack([trigger(20, 200, "Create a token that's a copy of ~."),
      buildStackEntry({ id: 21, source_id: 201, controller: 1, kind: { type: "Spell", data: { card_id: 201 } } })], {
      details: {
        "20": { source_name: "Scute Swarm", kind_label: "Triggered Ability", ability_kind: { type: "Triggered" } },
        "21": {
          source_name: "Swords to Plowshares", kind_label: "Spell",
          targets: [
            { target: { Object: 500 }, label: "Omnath, Locus of Mana" },
            { target: { Player: 0 }, label: "Player 1" },
          ],
        },
      },
    }).current;

    expect(list).toEqual([
      {
        id: 21, sourceId: 201, memberIds: [21], name: "Swords to Plowshares",
        controller: 1,
        kind: { type: "Spell" },
        targets: ["Omnath, Locus of Mana", "You"],
        targetRefs: [{ Object: 500 }, { Player: 0 }],
        paid: [],
        modes: [],
        choice: null,
      },
      {
        id: 20, sourceId: 200, memberIds: [20], name: "Scute Swarm",
        controller: 0,
        kind: { type: "Ability", label: "Triggered ability", description: "Create a token that's a copy of Scute Swarm." },
        targets: [],
        targetRefs: [],
        paid: [],
        modes: [],
        choice: null,
      },
    ]);
  });

  it("follows a changed controller", () => {
    const [entry] = showStack([buildStackEntry({ id: 21, source_id: 201, controller: 1 })], {
      details: { "21": { source_name: "Commandeer", kind_label: "Spell", controller: 2 } },
    }).current;

    expect(entry.controller).toBe(2);
  });

  it("says what was chosen and paid for a spell, but nothing of the mana, and no text of the engine's own", () => {
    const [entry] = showStack([buildStackEntry({ id: 21, source_id: 201, controller: 1 })], {
      details: { "21": {
        source_name: "Inscription of Abundance", kind_label: "Spell",
        paid: [
          { type: "XValue", data: { value: 4 } }, { type: "ManaSpent", data: { amount: 8 } },
          { type: "ColorsSpent", data: { distinct: 2 } },
          { type: "Kicked", data: { count: 1 } }, { type: "AdditionalCostPaid" },
          { type: "CastVariant", data: { variant: "GraveyardPermission { source: ObjectId(7) }" } }, { type: "Convoked", data: { count: 3 } },
        ],
        selected_mode_labels: ["Put two +1/+1 counters on target creature.", "Target player gains X life."],
      } },
    }).current;

    expect(entry.paid).toEqual(["X=4", "kicked", "extra cost", "convoked ×3"]);
    expect(entry.modes).toEqual(["Put two +1/+1 counters on target creature.", "Target player gains X life."]);
  });

  it("draws a group of the engine as one entry with all its members", () => {
    const list = showStack([trigger(10, 100), trigger(11, 101), trigger(12, 102), trigger(13, 300)], {
      groups: [
        { representative: 12, count: 3, member_ids: [10, 11, 12] },
        { representative: 13, count: 1, member_ids: [13] },
      ],
    }).current;

    expect(list.map(({ id, memberIds }) => ({ id, memberIds }))).toEqual([
      { id: 13, memberIds: [13] },
      { id: 12, memberIds: [10, 11, 12] },
    ]);
  });

  it("splits a group whose members are different choices", () => {
    const list = showStack([trigger(10, 100), trigger(11, 101)], {
      groups: [{ representative: 11, count: 2, member_ids: [10, 11] }],
    }, choosing(0, 10, 11)).current;

    expect(list.map(({ id, choice }) => ({ id, choice }))).toEqual([
      { id: 11, choice: 11 },
      { id: 10, choice: 10 },
    ]);
  });

  it("offers a folded group by the one member the engine accepts", () => {
    const list = showStack([trigger(10, 100), trigger(11, 101)], {
      groups: [{ representative: 11, count: 2, member_ids: [10, 11] }],
    }, choosing(0, 10)).current;

    expect(list).toHaveLength(1);
    expect(list[0]).toMatchObject({ id: 11, choice: 10 });
  });

  it("offers nothing while another player chooses", () => {
    const [entry] = showStack([trigger(10, 100)], {}, choosing(1, 10)).current;
    expect(entry.choice).toBeNull();
  });

  it("shows the card's name in the player's language", async () => {
    act(() => usePreferencesStore.setState({ language: "de" }));
    const list = showStack([buildStackEntry({ id: 21, source_id: 201, controller: 1 })], {
      details: { "21": { source_name: "Swords to Plowshares", kind_label: "Spell" } },
    });

    expect(list.current[0].name).toBe("Swords to Plowshares");
    await waitFor(() => expect(list.current[0].name).toBe("Schwerter zu Pflugscharen"));
  });
});
