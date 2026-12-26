/** Watch: `/replay?run=…&game=…` gets the game from the program that played it, and leads back to the results. */
import { act, cleanup, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { ReactNode } from "react";
import { Link, MemoryRouter, Route, Routes, useLocation } from "react-router";
import { afterEach, beforeEach, expect, it, vi } from "vitest";

import type { GameLogEntry } from "../../adapter/types";
import { usePreferencesStore } from "../../stores/preferencesStore";
import { useReplayStore } from "../../stores/replayStore";
import { gameObjectFactory } from "../../test/factories/gameObjectFactory";
import { gameStateFactory } from "../../test/factories/gameStateFactory";
import { FakeBotLab, runHeader } from "../../test/helpers/fakeBotLab";
import { setWindowSize } from "../../test/helpers/windowSize";
import { ReplayPage } from "../ReplayPage";

const adapter = vi.hoisted(() => ({ loaded: [] as string[], state: null as unknown }));

vi.mock("../../adapter/replay-adapter", () => ({
  ReplayAdapter: vi.fn().mockImplementation(function () {
    return {
      initialize: async () => {},
      loadReplay: async (replay: string) => {
        adapter.loaded.push(replay);
        return 3;
      },
      header: async () => ({}),
      seek: async () => adapter.state,
      dispose: () => {},
    };
  }),
}));
vi.mock("../../audio/useAudioContext", () => ({ useAudioContext: () => undefined }));
vi.mock("../../components/board/GameBoard", () => ({
  GameBoard: ({ oppHud, playerHud }: { oppHud?: ReactNode; playerHud?: ReactNode }) => (
    <div data-testid="classic-board">{oppHud}{playerHud}</div>
  ),
}));
vi.mock("../../components/hud/PlayerHud", () => ({ PlayerHud: () => <div data-testid="player-hud" /> }));
vi.mock("../../components/hud/OpponentHud", () => ({ OpponentHud: () => <div data-testid="opponent-hud" /> }));
vi.mock("../../components/hand/PlayerHand", () => ({ PlayerHand: () => <div data-testid="player-hand" /> }));

const entry = (turn: number, text: string): GameLogEntry => ({
  seq: 0, turn, phase: "PreCombatMain", category: "Stack", segments: [{ type: "Text", value: text }],
  presentation: { importance: "Essential", tone: "Neutral", boundary: "None", visibility: "Public" },
});
const RUN = runHeader({ id: "1-1" });

function AddressProbe() {
  const { pathname, search, state } = useLocation();
  return <div data-testid="address">{pathname + search} {JSON.stringify(state)}</div>;
}
function openPage(state?: object) {
  render(
    <MemoryRouter initialEntries={[{ pathname: "/replay", search: "?run=1-1&game=12", state }]}>
      <AddressProbe />
      <Link to="/replay?run=1-1&game=12" role="button">Same game</Link>
      <Link to="/replay?run=1-1&game=13" role="button">Next game</Link>
      <Routes>
        <Route path="/replay" element={<ReplayPage />} />
        <Route path="*" element={null} />
      </Routes>
    </MemoryRouter>,
  );
}
const back = () => userEvent.click(screen.getByRole("button", { name: "Back to the results" }));

let lab: FakeBotLab;
let restoreWindow: () => void;
beforeEach(() => {
  restoreWindow = setWindowSize(1536, 864);
  adapter.loaded = [];
  adapter.state = gameStateFactory.withPlayers(0, 1).priority(0).build();
  usePreferencesStore.setState({ soloView: "table", logPanelLastChoice: "open" });
  lab = new FakeBotLab();
  lab.runs = [RUN];
  lab.replay = { status: 200, body: { replay: { actions: [1] }, log: [[entry(1, "Plays Mountain")], [], [entry(2, "Casts Goblin Guide")]], turn_starts: [1, 3], matches: "Same" } };
  vi.stubGlobal("fetch", lab.fetch);
});
afterEach(() => {
  cleanup();
  restoreWindow();
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

it("loads the game from the program and shows it as a table, with the steps in the place of the decision", async () => {
  openPage();
  expect(screen.getByText(/^The bot plays game 12 again/)).toBeInTheDocument();

  expect(await screen.findByTestId("table-view")).toBeInTheDocument();
  expect(lab.requests).toEqual(["GET /solo/bots/runs/1-1/games/12/replay"]);
  expect(adapter.loaded).toEqual(['{"actions":[1]}']);
  expect(screen.queryByTestId("classic-board")).toBeNull();
  const controls = screen.getByRole("region", { name: "Replay" });
  expect(within(controls).getByRole("button", { name: "Play" })).toBeInTheDocument();
  expect(screen.queryByRole("region", { name: "Your decision" })).toBeNull();
});

it("shows in the table's log what has happened until the step", async () => {
  openPage();
  const log = await screen.findByRole("region", { name: "Log" });
  expect(log).toHaveTextContent("Nothing has happened yet.");

  await act(() => useReplayStore.getState().seek(1));
  expect(log).toHaveTextContent("Plays Mountain");
  expect(log).not.toHaveTextContent("Casts Goblin Guide");
  await userEvent.click(screen.getByRole("button", { name: "Next turn" }));
  expect(log).toHaveTextContent("Casts Goblin Guide");
});

it.each([
  ["the window is small", () => void setWindowSize(1100, 800)],
  ["the player likes the classic board", () => usePreferencesStore.setState({ soloView: "classic" })],
])("takes the classic board when %s, with the log beside it", async (_, arrange) => {
  arrange();
  openPage();

  expect(await screen.findByTestId("classic-board")).toBeInTheDocument();
  expect(screen.queryByTestId("table-view")).toBeNull();
  await act(() => useReplayStore.getState().seek(1));
  if (!screen.queryByRole("region", { name: "Game log panel" })) {
    await userEvent.click(screen.getByRole("button", { name: "Log" }));
  }
  expect(screen.getByRole("region", { name: "Game log panel" })).toHaveTextContent("Plays Mountain");
});

it("leads back to the results it was opened from, or else to those of the run", async () => {
  const place = { run: "1-1", game: 12, filter: "won" };
  openPage({ results: "/bots?run=1-0&run=1-1", place });
  await screen.findByTestId("table-view");
  await back();
  expect(screen.getByTestId("address")).toHaveTextContent(`/bots?run=1-0&run=1-1 ${JSON.stringify({ place })}`);
  cleanup();

  openPage();
  await screen.findByTestId("table-view");
  await back();
  expect(screen.getByTestId("address")).toHaveTextContent('/bots?run=1-1 {"place":{"run":"1-1","game":12,"filter":"all"}}');
});

it.each([
  ["as a table", "table", "table-view"],
  ["on the classic board", "classic", "classic-board"],
] as const)("says %s when the game went another way this time", async (_, soloView, view) => {
  usePreferencesStore.setState({ soloView });
  openPage();
  await screen.findByTestId(view);
  expect(screen.queryByText(/^This game went differently/)).toBeNull();
  cleanup();

  Object.assign(lab.replay.body as object, { matches: "Different" });
  openPage();
  await screen.findByTestId(view);
  expect(screen.getByText("This game went differently when it was played again.")).toBeInTheDocument();
});

it("says of no card that it can't be played, as nobody plays here", async () => {
  const bolt = gameObjectFactory.withId(7).ownedBy(0).controlledBy(0).instant().named("Lightning Bolt").inHand().build();
  adapter.state = gameStateFactory.withPlayers({ id: 0, hand: [7] }, 1).withObjects(bolt).priority(0).build();
  openPage();
  const card = await screen.findByRole("button", { name: /^Lightning Bolt/ });
  expect(card).not.toHaveAccessibleName(/Can't be played now/);
  expect(card.style.opacity).toBe("");

  await userEvent.hover(card);
  const preview = screen.getByRole("region", { name: "Card you point at" });
  await waitFor(() => expect(preview).toHaveTextContent("Lightning Bolt"));
  expect(preview).not.toHaveTextContent("Can't be played now");
});

it("opens a graveyard from the table", async () => {
  const shock = gameObjectFactory.withId(8).ownedBy(0).controlledBy(0).instant().named("Shock").inGraveyard().build();
  adapter.state = gameStateFactory.withPlayers({ id: 0, graveyard: [8] }, 1).withObjects(shock).priority(0).build();
  openPage();
  await userEvent.click(await screen.findByRole("button", { name: /Graveyard 1/ }));

  expect(await screen.findByRole("dialog")).toHaveTextContent("Graveyard");
});

it("asks for another game when the address changes, and forgets why the first one couldn't be shown", async () => {
  lab.replay = { status: 409, body: { type: "OtherBuild" } };
  openPage();
  await screen.findByRole("alert");
  const { answer } = lab.holdReplay();
  await userEvent.click(screen.getByRole("button", { name: "Next game" }));

  expect(await screen.findByText(/^The bot plays game 13 again/)).toBeInTheDocument();
  expect(screen.queryByRole("alert")).toBeNull();
  answer();
  expect(await screen.findByRole("alert")).toBeInTheDocument();
});

it("shows life totals and the hand on the classic board", async () => {
  usePreferencesStore.setState({ soloView: "classic" });
  openPage();
  const board = await screen.findByTestId("classic-board");

  expect(within(board).getByTestId("player-hud")).toBeInTheDocument();
  expect(within(board).getByTestId("opponent-hud")).toBeInTheDocument();
  expect(screen.getByTestId("player-hand")).toBeInTheDocument();
});

it.each([
  [{ status: 409, body: { type: "OtherBuild" } }, "This game was played by another version of the program, so it can't be watched."],
  [{ status: 404, body: { type: "NotFound" } }, "This run has no finished game 12."],
  [{ status: 409, body: { type: "Unreadable" } }, "This version can't read this run."],
  [{ status: 500, body: { type: "Failed", reason: "?" } }, "The game couldn't be played again."],
])("says why there is nothing to watch: %o", async (answer, text) => {
  lab.replay = answer;
  openPage();

  expect(await screen.findByRole("alert")).toHaveTextContent(text);
  // Only what may be different the next time is worth another try.
  expect(screen.queryAllByRole("button", { name: "Try again" })).toHaveLength(answer.status === 500 ? 1 : 0);
  expect(screen.queryByRole("button", { name: "Choose Replay File" })).toBeNull();
  await back();
  expect(screen.getByTestId("address")).toHaveTextContent("/bots?run=1-1");
});

it("says when the window is closed, and tries again when asked", async () => {
  lab.closed = true;
  openPage();
  expect(await screen.findByRole("alert")).toHaveTextContent("The black window is closed.");

  lab.closed = false;
  await userEvent.click(screen.getByRole("button", { name: "Try again" }));
  await waitFor(() => expect(screen.getByTestId("table-view")).toBeInTheDocument());
});

it("keeps waiting for a game that takes long, without a word about the window, and asks for it only once", async () => {
  vi.useFakeTimers({ shouldAdvanceTime: true });
  const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
  const { answer } = lab.holdReplay();
  openPage();
  await act(() => vi.advanceTimersByTimeAsync(59_000));
  expect(screen.getByRole("status")).toHaveTextContent("The bot plays game 12 again.");
  await act(() => vi.advanceTimersByTimeAsync(2_000));
  expect(screen.getByRole("status")).toHaveTextContent(
    "This game takes longer than usual. The bot is still playing. You can wait or go back to the results.",
  );
  await act(() => vi.advanceTimersByTimeAsync(600_000));
  expect(screen.queryByRole("alert")).toBeNull();
  expect(screen.queryByRole("button", { name: "Try again" })).toBeNull();

  await user.click(screen.getByRole("button", { name: "Back to the results" }));
  await user.click(screen.getByRole("button", { name: "Same game" }));
  expect(screen.getByRole("status")).toHaveTextContent("The bot plays game 12 again.");
  vi.useRealTimers();
  answer();
  expect(await screen.findByTestId("table-view")).toBeInTheDocument();
  expect(lab.requests).toEqual(["GET /solo/bots/runs/1-1/games/12/replay"]);
});

it("says so when a game takes too long for the browser, and doesn't start it a second time", async () => {
  const { breakOff } = lab.holdReplay();
  openPage();
  breakOff();

  expect(await screen.findByRole("alert")).toHaveTextContent("This game takes too long to play again.");
  expect(screen.queryByRole("button", { name: "Try again" })).toBeNull();
});

it("asks no program and shows no log for a file that the player chooses", async () => {
  render(<MemoryRouter initialEntries={["/replay"]}><ReplayPage /></MemoryRouter>);
  expect(screen.getByRole("button", { name: "Choose Replay File" })).toBeInTheDocument();
  await act(() => useReplayStore.getState().loadReplay("{}"));

  expect(screen.getByTestId("classic-board")).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Log" })).toBeNull();
  expect(screen.queryByRole("region", { name: "Game log panel" })).toBeNull();
  expect(screen.getByRole("button", { name: "Back to Menu" })).toBeInTheDocument();
  expect(lab.requests).toEqual([]);
});
