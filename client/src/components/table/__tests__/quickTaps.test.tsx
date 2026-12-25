/**
 * Quick clicks on lands, on the path that a click really takes: the rows, the dispatch pipeline and an engine that is
 * still at work on the first click when the next ones come.
 */
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { GameAction, GameState, ObjectAction, ObjectId } from "../../../adapter/types";
import { abandonPendingDispatches, isDispatchIdle } from "../../../game/dispatch";
import { useGameStore } from "../../../stores/gameStore";
import { useMultiplayerStore } from "../../../stores/multiplayerStore";
import { usePreferencesStore } from "../../../stores/preferencesStore";
import { useUiStore } from "../../../stores/uiStore";
import { gameObjectFactory } from "../../../test/factories/gameObjectFactory";
import { gameStateFactory } from "../../../test/factories/gameStateFactory";
import { goldfishEngine } from "../../../test/helpers/goldfishEngine";
import { TableBoard } from "../TableBoard";
import { YourRows } from "../YourRows";

vi.mock("../../../services/gamePersistence", async (importOriginal) => ({
  ...await importOriginal<typeof import("../../../services/gamePersistence")>(),
  loadCheckpoints: vi.fn().mockResolvedValue([]),
  saveOwnedLocalGame: vi.fn().mockResolvedValue(true),
}));
vi.mock("../../../hooks/useCardImage.ts", () => ({ useCardImage: () => ({ src: null, isLoading: false }) }));

const FORESTS = [1, 2, 3, 4, 5, 6], ISLANDS = [11, 12];
const tap = (object_id: ObjectId): GameAction => ({ type: "TapLandForMana", data: { selection: {
  source: { object_id, incarnation: 1 }, ability_index: null, mana_type: "Green", output: { type: "Concrete", data: "Green" },
  atomic_combination: null, restrictions: [], penalty: "None", taps_for_mana: [],
} } });
/** As the engine writes what a card offers: with an id that belongs to the action. */
const offer = (action: GameAction): ObjectAction[] => [{ ...action, interactionActionId: `a${JSON.stringify(action)}` as ObjectAction["interactionActionId"] }];
const lands = (name: string, ids: readonly number[]) =>
  ids.map((id) => gameObjectFactory.land().named(name).withId(id).build({ has_mana_ability: true }));

let engine: ReturnType<typeof goldfishEngine>;

beforeEach(async () => {
  localStorage.clear();
  abandonPendingDispatches();
  useGameStore.getState().reset();
  useMultiplayerStore.setState({ activePlayerId: 0, isSpectator: false });
  usePreferencesStore.setState({ animationSpeedMultiplier: 0, spellPaymentMode: "auto" });
  engine = goldfishEngine(gameStateFactory.withPlayers(0, 1).activePlayer(0)
    .withObjects(...lands("Forest", FORESTS), ...lands("Island", ISLANDS)).priority(0).build());
  engine.offerByCard((state) => Object.fromEntries(
    state.battlefield.filter((id) => !state.objects[id].tapped).map((id) => [id, offer(tap(id))]),
  ));
  useGameStore.getState().setGameMode("ai");
  useGameStore.setState({ soloPractice: true });
  await expect(useGameStore.getState().initGame("quick-taps", engine.adapter)).resolves.toBe("installed");
  render(<TableBoard><YourRows onPiles={() => {}} /></TableBoard>);
});
afterEach(() => {
  cleanup();
  abandonPendingDispatches();
  useGameStore.getState().reset();
  useUiStore.setState(useUiStore.getInitialState(), true);
});

const pile = (name: string, state = "Ready") => screen.getByRole("button", { name: new RegExp(`^${name},.* ${state}`) });
const tapped = (state: GameState = engine.live()) => state.battlefield.filter((id) => state.objects[id].tapped);
/** Clicks that the engine gets no time to answer in between, as part of one double click or each on its own. */
async function click(...presses: [land: HTMLElement, detail: number][]) {
  const answer = engine.keepBusy();
  for (const [land, detail] of presses) {
    fireEvent.click(land, { detail });
    await act(async () => {});
  }
  answer();
  await act(async () => vi.waitFor(() => expect(isDispatchIdle()).toBe(true)));
}

describe("quick clicks on lands", () => {
  it("each tap another land of a pile, also while the engine is still at work on the first", async () => {
    const forests = pile("Forest");
    await click([forests, 1], [forests, 2], [forests, 3], [forests, 4], [forests, 5]);

    expect(tapped()).toEqual([1, 2, 3, 4, 5]);
    expect(pile("Forest", "Tapped")).toHaveAccessibleName(/×5/);
  });

  it("tap no more lands than there are", async () => {
    const forests = pile("Forest");
    await click(...Array.from({ length: 9 }, (_, at): [HTMLElement, number] => [forests, at + 1]));

    expect(tapped()).toEqual(FORESTS);
  });

  it("tap lands of two piles, one after the other", async () => {
    await click([pile("Forest"), 1], [pile("Island"), 1], [pile("Forest"), 1]);

    expect(tapped()).toEqual([1, 2, 11]);
  });

  it("take the taps back one by one", async () => {
    await click([pile("Forest"), 1], [pile("Forest"), 2], [pile("Forest"), 3]);
    const turned = pile("Forest", "Tapped");
    await click([turned, 1], [turned, 2]);

    expect(tapped()).toHaveLength(1);
  });

  it("tap a pile under the player's own way of paying, too", async () => {
    usePreferencesStore.setState({ spellPaymentMode: "manual" });
    await click([pile("Forest"), 1], [pile("Forest"), 2]);

    expect(tapped()).toEqual([1, 2]);
  });

  it("wait their turn behind an action that takes a land away, and then only use what is left", async () => {
    const forests = pile("Forest");
    engine.scriptNext((state) => ({ state: { ...state, battlefield: state.battlefield.filter((id) => id !== 2) } }));
    await click([forests, 1], [forests, 2]);

    expect(engine.live().battlefield).not.toContain(2);
    expect(tapped()).toEqual([]);
    expect(isDispatchIdle()).toBe(true);
  });
});
