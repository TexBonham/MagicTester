/** Watch: `/replay?run=…&game=…` gets the game from the program that played it, and leads back to the results. */
import { act, cleanup, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter, Route, Routes, useLocation } from "react-router";
import { afterEach, beforeEach, expect, it, vi } from "vitest";

import type { GameLogEntry } from "../../adapter/types";
import { usePreferencesStore } from "../../stores/preferencesStore";
import { useReplayStore } from "../../stores/replayStore";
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
vi.mock("../../components/board/GameBoard", () => ({ GameBoard: () => <div data-testid="classic-board" /> }));

const entry = (turn: number, text: string): GameLogEntry => ({
  seq: 0, turn, phase: "PreCombatMain", category: "Stack", segments: [{ type: "Text", value: text }],
  presentation: { importance: "Essential", tone: "Neutral", boundary: "None", visibility: "Public" },
});
const RUN = runHeader({ id: "1-1" });

function AddressProbe() {
  const { pathname, search } = useLocation();
  return <div data-testid="address">{pathname + search}</div>;
}
function openPage(state?: object) {
  render(
    <MemoryRouter initialEntries={[{ pathname: "/replay", search: "?run=1-1&game=12", state }]}>
      <AddressProbe />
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
  lab.replay = { status: 200, body: { replay: { actions: [1] }, log: [[entry(1, "Plays Mountain")], [], [entry(2, "Casts Goblin Guide")]] } };
  vi.stubGlobal("fetch", lab.fetch);
});
afterEach(() => {
  cleanup();
  restoreWindow();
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
  openPage({ results: "/bots?run=1-0&run=1-1" });
  await screen.findByTestId("table-view");
  await back();
  expect(screen.getByTestId("address")).toHaveTextContent("/bots?run=1-0&run=1-1");
  cleanup();

  openPage();
  await screen.findByTestId("table-view");
  await back();
  expect(screen.getByTestId("address")).toHaveTextContent("/bots?run=1-1");
});

it.each([
  [{ status: 409, body: { type: "OtherBuild" } }, "This game was played by another version of the program, so it can't be watched."],
  [{ status: 500, body: { type: "Failed", reason: "?" } }, "The game couldn't be played again."],
])("says why there is nothing to watch: %o", async (answer, text) => {
  lab.replay = answer;
  openPage();

  expect(await screen.findByRole("alert")).toHaveTextContent(text);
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
