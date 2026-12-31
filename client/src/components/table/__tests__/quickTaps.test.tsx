/**
 * Quick clicks on lands and quick presses of Space, on the path that a click really takes: the rows, the dispatch pipeline and an engine that is
 * still at work on the first click when the next ones come.
 */
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { GameAction, GameState, ObjectAction, ObjectId } from "../../../adapter/types";
import { abandonPendingDispatches, dispatchAction, dispatchActionRun, isDispatchIdle, undoLastAction } from "../../../game/dispatch";
import { DOUBLE_PRESS_MS } from "../../../game/passPress";
import { forgetPassPresses } from "../../../game/passPressState";
import { useKeyboardShortcuts } from "../../../hooks/useKeyboardShortcuts";
import { useGameStore } from "../../../stores/gameStore";
import { useMultiplayerStore } from "../../../stores/multiplayerStore";
import { usePreferencesStore } from "../../../stores/preferencesStore";
import { useUiStore } from "../../../stores/uiStore";
import { gameObjectFactory } from "../../../test/factories/gameObjectFactory";
import { buildStackEntry, gameStateFactory } from "../../../test/factories/gameStateFactory";
import { goldfishEngine, HUMAN } from "../../../test/helpers/goldfishEngine";
import { TableBoard } from "../TableBoard";
import { YourRows } from "../YourRows";

vi.mock("../../../services/gamePersistence", async (importOriginal) => ({
  ...await importOriginal<typeof import("../../../services/gamePersistence")>(),
  loadCheckpoints: vi.fn().mockResolvedValue([]),
  saveOwnedLocalGame: vi.fn().mockResolvedValue(true),
}));
vi.mock("../../../hooks/useCardImage.ts", () => ({ useCardImage: () => ({ src: null, isLoading: false }) }));

const FORESTS = [1, 2, 3, 4, 5, 6], ISLANDS = [11, 12], CLUES = [21, 22, 23];
const PASS: GameAction = { type: "PassPriority" };
const PAY = PASS;
const investigate = (source_id: ObjectId): GameAction => ({ type: "ActivateAbility", data: { source_id, ability_index: 0 } });
const tap = (object_id: ObjectId): GameAction => ({ type: "TapLandForMana", data: { selection: {
  source: { object_id, incarnation: 1 }, ability_index: null, mana_type: "Green", output: { type: "Concrete", data: "Green" },
  atomic_combination: null, restrictions: [], penalty: "None", taps_for_mana: [],
} } });
/** As the engine writes what a card offers: with an id that belongs to the action. */
const offer = (action: GameAction): ObjectAction[] => [{ ...action, interactionActionId: `a${JSON.stringify(action)}` as ObjectAction["interactionActionId"] }];
const lands = (name: string, ids: readonly number[]) =>
  ids.map((id) => gameObjectFactory.land().named(name).withId(id).build({ has_mana_ability: true }));

let engine: ReturnType<typeof goldfishEngine>;

async function start(change: (state: GameState) => GameState = (state) => state): Promise<void> {
  engine = goldfishEngine(change(gameStateFactory.withPlayers(0, 1).activePlayer(0)
    .withObjects(
      ...lands("Forest", FORESTS), ...lands("Island", ISLANDS),
      ...CLUES.map((id) => gameObjectFactory.artifact().named("Clue").withId(id).build()),
    ).priority(0).build()));
  engine.offerByCard((state) => Object.fromEntries(
    state.battlefield.filter((id) => !state.objects[id].tapped)
      .map((id) => [id, offer(CLUES.includes(id) ? investigate(id) : tap(id))]),
  ));
  useGameStore.getState().setGameMode("ai");
  useGameStore.setState({ soloPractice: true });
  await expect(useGameStore.getState().initGame("quick-taps", engine.adapter)).resolves.toBe("installed");
  render(<TableBoard><YourRows onPiles={() => {}} /></TableBoard>);
}

beforeEach(() => {
  localStorage.clear();
  abandonPendingDispatches();
  useGameStore.getState().reset();
  useMultiplayerStore.setState({ activePlayerId: 0, isSpectator: false });
  usePreferencesStore.setState({ animationSpeedMultiplier: 0, spellPaymentMode: "auto" });
});
afterEach(() => {
  cleanup();
  abandonPendingDispatches();
  useGameStore.getState().reset();
  useUiStore.setState(useUiStore.getInitialState(), true);
});

const pile = (name: string, state = "Ready") => screen.getByRole("button", { name: new RegExp(`^${name},.* ${state}`) });
const tapped = (state: GameState = engine.live()) => state.battlefield.filter((id) => state.objects[id].tapped);
/** What the engine was sent, without the id that a card's offer has. */
const sent = () => engine.mutateLocal.mock.calls.flatMap(([{ command }]) =>
  (command.kind === "action" ? [{ type: command.action.type, data: "data" in command.action ? command.action.data : undefined }] : []));
/** What is done here, the engine gets no time to answer in between. */
async function atOnce(act_: () => Promise<void>) {
  const answer = engine.keepBusy();
  await act_();
  answer();
  await act(async () => vi.waitFor(() => expect(isDispatchIdle()).toBe(true)));
}
/** Clicks as part of one double click or each on its own. */
async function press(...presses: [tile: HTMLElement, detail: number][]) {
  for (const [tile, detail] of presses) {
    fireEvent.click(tile, { detail });
    await act(async () => {});
  }
}
const click = (...presses: [tile: HTMLElement, detail: number][]) => atOnce(() => press(...presses));

describe("quick clicks on lands", () => {
  beforeEach(() => start());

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

describe("quick clicks before Undo", () => {
  beforeEach(() => start());

  it("take back only the last one that the engine had, and the others never happen", async () => {
    const forests = pile("Forest");
    await click([forests, 1]);
    await atOnce(async () => {
      await press([forests, 1], [forests, 2], [forests, 3]);
      void undoLastAction();
    });

    expect(sent().filter(({ type }) => type === "TapLandForMana")).toEqual([tap(1), tap(2)]);
    expect(tapped()).toEqual([1]);
  });

  it("take back the first one too, when nothing was done before it", async () => {
    await atOnce(async () => {
      await press([pile("Forest"), 1], [pile("Forest"), 2]);
      void undoLastAction();
    });

    expect(tapped()).toEqual([]);
  });
});

describe("Undo during a run of taps, as T begins one", () => {
  it("comes right after the tap that the engine had, takes it back, and ends the run", async () => {
    await start();
    const taps = [tap(1), tap(2), tap(3)];
    let run: Promise<void> | undefined;
    await atOnce(async () => {
      run = dispatchActionRun(() => taps.shift());
      await act(async () => {});
      void undoLastAction();
    });

    await expect(run).resolves.toBeUndefined();
    expect(sent()).toEqual([tap(1)]);
    expect(tapped()).toEqual([]);
  });
});

/** The player's own triggers, clicked through with Space: in the table view as fast as with the mouse. */
describe("quick presses of Space", () => {
  const TRIGGERS = [31, 32, 33, 34];
  function Shortcuts() {
    useKeyboardShortcuts();
    return null;
  }
  const space = async () => {
    fireEvent.keyDown(document.body, { key: " ", code: "Space" });
    fireEvent.keyUp(document.body, { key: " ", code: "Space" });
    // Asked every millisecond: the presses of this test have to follow each other within 250 ms.
    await act(async () => vi.waitFor(() => expect(isDispatchIdle()).toBe(true), { interval: 1 }));
  };
  beforeEach(async () => {
    forgetPassPresses();
    await start((state) => ({ ...state, stack: TRIGGERS.map((id) => buildStackEntry({ id, source_id: CLUES[0], controller: HUMAN })) }));
    render(<Shortcuts />);
    for (const _ of TRIGGERS) engine.scriptNext((state) => ({ state: { ...state, stack: state.stack.slice(0, -1) } }));
  });

  it("resolve one trigger each, however close together they come", async () => {
    const began = performance.now();
    for (const _ of TRIGGERS) await space();

    expect(performance.now() - began, "all of them within what counts as one double press").toBeLessThan(DOUBLE_PRESS_MS);
    expect(sent()).toEqual(TRIGGERS.map(() => PASS));
    expect(engine.live().stack).toEqual([]);
  });

  it("resolve one trigger while the key is held", async () => {
    await space();
    for (let repeat = 0; repeat < 5; repeat += 1) {
      fireEvent.keyDown(document.body, { key: " ", code: "Space", repeat: true });
      await act(async () => vi.waitFor(() => expect(isDispatchIdle()).toBe(true)));
    }

    expect(sent()).toEqual([PASS]);
  });
});

describe("quick clicks in a payment", () => {
  beforeEach(() => start((state) => ({ ...state, waiting_for: { type: "ManaPayment", data: { player: HUMAN } } })));
  const pay = () => { void dispatchAction(PAY); };

  it("pay with every land clicked before Pay, and tap none after it", async () => {
    const forests = pile("Forest");
    await atOnce(async () => {
      await press([forests, 1], [forests, 2], [forests, 3]);
      pay();
    });

    expect(sent()).toEqual([tap(1), tap(2), tap(3), PAY]);
    expect(tapped()).toEqual([1, 2, 3]);
  });

  it("tap nothing for a payment that is over", async () => {
    await atOnce(async () => {
      pay();
      await press([pile("Forest"), 1]);
    });

    expect(sent()).toEqual([PAY]);
    expect(tapped()).toEqual([]);
  });
});

describe("quick clicks on a pile with an ability that makes no mana", () => {
  beforeEach(() => start());

  it.each([["one double click", 2], ["two clicks", 1]])("use one card, as %s", async (_name, detail) => {
    const clues = screen.getByRole("button", { name: /^Clue/ });
    await click([clues, 1], [clues, detail]);

    expect(sent()).toEqual([investigate(21)]);
  });
});
