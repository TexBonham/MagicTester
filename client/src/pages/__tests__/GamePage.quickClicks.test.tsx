/** Quick clicks on one and the same question all count, on every board, although each board that comes has a new object
 *  for it. (That no press answers the next question unread is in GamePage.tableDecision.) */
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { MemoryRouter, Route, Routes } from "react-router";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { GameState } from "../../adapter/types";
import { dispatchAction } from "../../game/dispatch";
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

const curse = gameObjectFactory.enchantment().named("Curse of Opulence").ownedBy(0).withId(80)
  .build({ zone: "Battlefield", attached_to: { type: "Player", data: 1 } } as never);
const TABLE = gameStateFactory.withPlayers(0, 1, 2, 3).withObjects(curse).onTurn(5).activePlayer(0).inPhase("PreCombatMain");
const DERIVED = { derived: { turn: { owner: { type: "Individual", data: 0 } }, auras_attached_to_player: { 1: [80] } } };
const board = (waitingFor: object, extra: Partial<GameState> = {}) =>
  TABLE.waitingFor(waitingFor as GameState["waiting_for"]).build({ ...DERIVED, ...extra } as never);

type Game = Pick<GameStore, "gameMode" | "soloPractice">;
const ONLINE: Game = { gameMode: "online", soloPractice: false };
const BOTS: Game = { gameMode: "ai", soloPractice: false };
const SOLO: Game = { gameMode: "ai", soloPractice: true };

function open(gameState: GameState, game: Game) {
  setGameStoreForTest({ gameId: "g", gameState, legalActions: [], legalActionsByObject: {}, ...game });
  return render(
    <MemoryRouter initialEntries={["/game/g?mode=ai&difficulty=Passive&format=Commander&players=4&match=bo1"]}>
      <Routes><Route path="/game/:id" element={<GamePage />} /></Routes>
    </MemoryRouter>,
  );
}
/** The next board from the engine. */
const next = (gameState: GameState) => act(() => useGameStore.setState({ gameState, waitingFor: gameState.waiting_for }));
/** The browser counts the clicks that follow each other quickly in one place. */
const click = (element: Element, count: number) => {
  fireEvent.pointerDown(element);
  fireEvent.click(element, { detail: count });
};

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

describe("Toy Boat: \"Say 'Toy Boat' quickly\", once for each age counter", () => {
  const owes = (said: number, id = 7) => board({
    type: "UnlessPayment",
    data: {
      player: 0, pending_effect: {}, effect_description: "Sacrifice Toy Boat",
      cost: { type: "SayPhrase", phrase: "Toy Boat", pace: { type: "Quickly", max_gap_ms: 1000 }, repetitions: 3 - said },
    },
  }, { say_payment: { id, owed: 3, said, clock_ms: 0, last_seq: said } });
  const phrase = () => screen.getByRole("button", { name: /Toy Boat/ });
  const sayings = () => vi.mocked(dispatchAction).mock.calls.map(([action]) => action)
    .filter((action) => action.type === "SayPhrase" && action.data.report !== "Expiry").length;

  it.each<[string, Game, "table" | "classic"]>([
    ["an online game", ONLINE, "table"],
    ["a game against bots", BOTS, "table"],
    ["a solo game in the classic view", SOLO, "classic"],
    ["a solo game in the table view", SOLO, "table"],
  ])("hears three quick clicks in %s", (_name, game, view) => {
    usePreferencesStore.getState().setSoloView(view);
    open(owes(0), game);
    for (const count of [1, 2, 3]) {
      click(phrase(), count);
      expect(sayings()).toBe(count);
      if (count < 3) next(owes(count));
    }
  });

  it("does not begin the payment for the next Toy Boat with a click too many", () => {
    open(owes(2), SOLO);
    click(phrase(), 1);
    next(owes(0, 8));
    click(phrase(), 2);
    expect(sayings()).toBe(1);
    click(phrase(), 1);
    expect(sayings()).toBe(2);
  });
});

const X = () => board({
  type: "ChooseXValue",
  data: { player: 0, min: 0, max: 11, pending_cast: { object_id: 80, card_id: 80, cost: { type: "Cost", shards: ["X"], generic: 0 } } },
});
const amount = () => screen.getByRole<HTMLInputElement>("spinbutton", { name: "Enter X value" });

it.each([["online", ONLINE], ["against bots", BOTS]])("counts each quick click on X's plus, also when a board comes in between (%s)", (_name, game) => {
  open(X(), game);
  for (const count of [1, 2, 3, 4, 5, 6]) {
    click(screen.getByRole("button", { name: "Increase X value" }), count);
    if (count === 3) next(X());
  }
  expect(amount()).toHaveValue("6");
});

it.each([["online", ONLINE], ["against bots", BOTS]])("closes a player's curses, also when a board comes while the button is down (%s)", (_name, game) => {
  open(TABLE.priority(1).build(DERIVED as never), game);
  act(() => useUiStore.getState().setEnchantmentsDialogPlayer(1));
  const close = screen.getAllByRole("button", { name: /close/i }).at(-1)!;
  fireEvent.pointerDown(close);
  next(TABLE.priority(2).build(DERIVED as never));
  fireEvent.click(close, { detail: 1 });
  expect(useUiStore.getState().enchantmentsDialogPlayer).toBeNull();
});

it("keeps an open prompt and what was entered in it when a solo game becomes another", () => {
  usePreferencesStore.getState().setSoloView("classic");
  open(X(), SOLO);
  const field = amount();
  fireEvent.change(field, { target: { value: "7" } });
  act(() => useGameStore.setState({ soloPractice: false }));
  expect(amount()).toBe(field);
  expect(field).toHaveValue("7");
});
