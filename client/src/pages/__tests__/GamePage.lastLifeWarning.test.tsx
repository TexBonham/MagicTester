/** The engine names the answers that are paid for with the last life; the question says so, in the table view and on the classic board. */
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { MemoryRouter, Route, Routes } from "react-router";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { GameAction, GameState, ObjectAction } from "../../adapter/types";
import { useGameStore, type GameStore } from "../../stores/gameStore";
import { useMultiplayerStore } from "../../stores/multiplayerStore";
import { usePreferencesStore } from "../../stores/preferencesStore";
import { useUiStore } from "../../stores/uiStore";
import { gameObjectFactory } from "../../test/factories/gameObjectFactory";
import { gameStateFactory } from "../../test/factories/gameStateFactory";
import { setGameStoreForTest } from "../../test/helpers/gameStoreHelpers";
import { setWindowSize } from "../../test/helpers/windowSize";
import { GamePage } from "../GamePage";

vi.mock("../../providers/GameProvider.tsx", () => ({ GameProvider: ({ children }: { children: React.ReactNode }) => <>{children}</> }));
vi.mock("../../game/dispatch.ts", async (original) => ({
  ...await original<typeof import("../../game/dispatch")>(),
  dispatchAction: vi.fn(async () => undefined),
}));
vi.mock("../../hooks/useCardImage.ts", () => ({
  useCardImage: () => ({ src: "card.png", isLoading: false, isRotated: false, isFlip: false }),
  useCardBackImage: () => ({ src: null, isLoading: false }),
}));
vi.mock("../../audio/useAudioContext.ts", () => ({ useAudioContext: () => undefined }));
vi.mock("../../hooks/useGameplayPreferencesSync.ts", () => ({ useGameplayPreferencesSync: () => undefined }));
vi.mock("../../hooks/useCardDataMeta.ts", () => ({ useCardDataMeta: () => null, formatRelativeDate: () => "" }));

const WARNING = "Paying this takes your last life.";
const mana = (generic: number) => ({ type: "Cost", shards: [], generic });

const TABLE = gameStateFactory
  .withPlayers(0, 1)
  .withObjects(
    gameObjectFactory.creature(2, 2).named("Bear").withId(10).build(),
    gameObjectFactory.sorcery().named("Doomskar").withId(30)
      .build({ zone: "Hand", mana_cost: { type: "Cost", shards: ["PhyrexianGreen"], generic: 0 } }),
  )
  .onTurn(5).activePlayer(0).inPhase("PreCombatMain");
const TURN = { turn: { owner: { type: "Individual", data: 0 } }, pass_destination: { type: "Step", data: "End" } };
const asks = (waitingFor: object, named: GameAction[]) =>
  TABLE.waitingFor(waitingFor as GameState["waiting_for"]).build({ derived: { ...TURN, last_life_answers: named } } as never);

function open(gameState: GameState, store: Omit<Partial<GameStore>, "gameState"> = {}) {
  setGameStoreForTest({ gameId: "g", gameMode: "ai", gameState, soloPractice: true, legalActions: [], legalActionsByObject: {}, ...store });
  return render(
    <MemoryRouter initialEntries={["/game/g?mode=ai&difficulty=Passive&format=Commander&players=2&match=bo1"]}>
      <Routes><Route path="/game/:id" element={<GamePage />} /></Routes>
    </MemoryRouter>,
  );
}

let restoreWindow: () => void;
beforeEach(() => {
  restoreWindow = setWindowSize(1536, 864);
  localStorage.clear();
  act(() => {
    useMultiplayerStore.setState({ activePlayerId: 0, isSpectator: false, actionPending: false, playerNames: new Map() });
    usePreferencesStore.setState({ dismissedFlowHelpNudge: true, dismissedSandboxToolsNudge: true, dismissedReportCardNudge: true });
  });
});
afterEach(() => {
  cleanup();
  vi.clearAllMocks();
  act(() => {
    restoreWindow();
    useGameStore.getState().reset();
    useGameStore.setState({ soloPractice: false });
    useUiStore.setState(useUiStore.getInitialState(), true);
    usePreferencesStore.setState(usePreferencesStore.getInitialState(), true);
  });
});

const VIEWS = ["table", "classic"] as const;
const inView = (view: (typeof VIEWS)[number]) => act(() => usePreferencesStore.getState().setSoloView(view));

/** What is asked, the answer that pays, and the name of its button. */
const QUESTIONS: [string, object, GameAction, RegExp][] = [
  [
    "you may",
    { type: "OptionalEffectChoice", data: { player: 0, source_id: 10, description: "you may pay {1}." } },
    { type: "DecideOptionalEffect", data: { accept: true } },
    /^Yes/,
  ],
  [
    "you may, with a choice of costs",
    { type: "ResolutionOptionalPaymentChoice", data: { player: 0, source_id: 10, costs: [
      { index: 0, cost: { type: "PayLife", amount: { type: "Fixed", value: 1 } } },
      { index: 1, cost: { type: "Mana", cost: mana(2) } },
    ] } },
    { type: "ChooseResolutionOptionalPaymentBranch", data: { choice: { type: "Pay", data: { index: 1 } } } },
    /^Pay \{?2/,
  ],
  [
    "unless you pay",
    { type: "UnlessPayment", data: { player: 0, cost: { type: "Mana", cost: mana(3) }, pending_effect: {}, effect_description: "counter Bear" } },
    { type: "PayUnlessCost", data: { pay: true } },
    /^Pay/,
  ],
  [
    "unless you pay, with a choice of costs",
    { type: "UnlessPaymentChooseCost", data: { player: 0, costs: [{ type: "PayLife", amount: 1 }, { type: "PayLife", amount: 3 }], pending_effect: {} } },
    { type: "ChooseUnlessCostBranch", data: { choice: { type: "Pay", data: { index: 1 } } } },
    /3/,
  ],
  [
    "a tax on attacking",
    { type: "CombatTaxPayment", data: {
      player: 0, context: { type: "Attacking" }, total_cost: mana(2), per_creature: [[10, mana(2)]], pending: { type: "Attack", data: { attacks: [] } },
    } },
    { type: "PayCombatTax", data: { accept: true } },
    /^Pay/,
  ],
  [
    "as this enters",
    { type: "ReplacementChoice", data: { player: 0, candidate_count: 2, kind: { type: "OptionalBranch" }, candidates: [
      { source_id: 10, source_name: "Bear", description: "Pay 2 life" }, { source_id: 10, source_name: "Bear", description: "Enters tapped" },
    ] } },
    { type: "ChooseReplacement", data: { index: 0 } },
    /^Pay 2 life/,
  ],
  [
    "a Defiler",
    { type: "DefilerPayment", data: { player: 0, life_cost: 2, mana_reduction: mana(0), pending_cast: {} } },
    { type: "DecideOptionalCost", data: { index: 0 } },
    /^Pay 2/,
  ],
  [
    "an additional cost with a choice",
    { type: "OptionalCostChoice", data: { player: 0, times_kicked: 0, pending_cast: {}, cost: { type: "Choice", data: [
      { type: "PayLife", amount: { type: "Fixed", value: 4 } }, { type: "Mana", cost: mana(4) },
    ] } } },
    { type: "DecideOptionalCost", data: { index: 0 } },
    /4 life/i,
  ],
];

describe("the warning before the last life is paid", () => {
  describe.each(VIEWS)("in the %s view", (view) => {
    it.each(QUESTIONS)("stands on the answer that pays: %s", (_what, waitingFor, pays, name) => {
      inView(view);
      open(asks(waitingFor, [pays]));
      expect(screen.getAllByText(WARNING)).toHaveLength(1);
      const button = screen.getByRole("button", { name });
      const told = button.textContent?.includes(WARNING)
        || document.getElementById(button.getAttribute("aria-describedby") ?? "")?.textContent === WARNING;
      expect(told).toBe(true);

      act(() => useGameStore.setState({ gameState: asks(waitingFor, []) }));
      expect(screen.queryByText(WARNING)).toBeNull();
    });

    it("stands beside the amounts that take the last life, and only those", () => {
      inView(view);
      const amount = (value: number): GameAction => ({ type: "SubmitPayAmount", data: { amount: value } });
      const resource = { type: "ManaGeneric", data: { base_cost: mana(0), composition: "PerUnit" } };
      open(asks({ type: "PayAmountChoice", data: { player: 0, resource, min: 0, max: 3, source_id: 10 } }, [amount(2), amount(3)]));
      const entry = screen.getByLabelText("Choose amount to pay");
      for (const [value, warned] of [["1", false], ["2", true], ["3", true], ["0", false]] as const) {
        fireEvent.change(entry, { target: { value } });
        expect(screen.queryAllByText(WARNING)).toHaveLength(warned ? 1 : 0);
      }
    });

    it("stands beside the Phyrexian pips that are paid with life", () => {
      inView(view);
      const shards = [{ shard_index: 0, color: "Green", options: { type: "ManaOrLife" } }];
      open(asks(
        { type: "PhyrexianPayment", data: { player: 0, spell_object: 30, shards } },
        [{ type: "SubmitPhyrexianChoices", data: { choices: [{ type: "PayLife" }] } }],
      ));
      expect(screen.queryByText(WARNING)).toBeNull();
      // The pip's own button has no name.
      const pip = screen.getAllByRole("button").filter((button) => button.className.includes("bg-gray-800 text-gray-300"));
      expect(pip).toHaveLength(1);
      fireEvent.click(pip[0]);
      expect(screen.getAllByText(WARNING)).toHaveLength(1);
    });

    it("stands beside the cards that are kept for life", () => {
      inView(view);
      open(asks(
        { type: "DrawnThisTurnTopdeckChoice", data: { player: 0, cards: [10, 30], count: 2, min_count: 1, life_payment: 4, source_id: 10 } },
        [{ type: "SelectCards", data: { cards: [10] } }],
      ));
      expect(screen.queryByText(WARNING)).toBeNull();
      fireEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: /Bear/ }));
      expect(screen.getAllByText(WARNING)).toHaveLength(1);
    });

    it("stands on the row of a card's special action", () => {
      inView(view);
      const foretell: ObjectAction = { type: "Foretell", data: { object_id: 30, card_id: 1 } };
      open(asks({ type: "Priority", data: { player: 0 } }, [foretell]), {
        legalActionsByObject: { 30: [{ ...foretell, interactionActionId: "a1" as never }] },
      });
      expect(screen.queryByText(WARNING)).toBeNull();
      act(() => useUiStore.getState().setPendingAbilityChoice({ objectId: 30, actions: [{ ...foretell, interactionActionId: "a1" as never }] }));
      expect(screen.getAllByText(WARNING)).toHaveLength(1);
    });

    it("stands on an action that is offered beside the pass", () => {
      inView(view);
      const end: GameAction = { type: "EndContinuousEffect", data: { group: 1, source_name: "Bear", cost: mana(2) as never } };
      open(asks({ type: "Priority", data: { player: 0 } }, [end]), { endContinuousEffectOffers: [end] as never });
      expect(screen.getAllByText(WARNING)).toHaveLength(1);
    });
  });
});
