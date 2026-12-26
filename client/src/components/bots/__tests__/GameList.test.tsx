import { cleanup, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter, useLocation, useNavigate } from "react-router";
import { afterEach, expect, it } from "vitest";

import { runGames, runHeader } from "../../../test/helpers/fakeBotLab";
import { GameList } from "../GameList";

afterEach(cleanup);

const RUN = runHeader({ id: "1-1", games: 5000, finished: 5000 });

function AddressProbe() {
  const { pathname, search, state } = useLocation();
  const navigate = useNavigate();
  return (
    <>
      <div data-testid="address">{pathname + search} {JSON.stringify(state)}</div>
      <button type="button" onClick={() => void navigate(-1)}>Browser back</button>
    </>
  );
}
function renderGames(count: number, build = RUN.build) {
  render(
    <MemoryRouter initialEntries={["/bots?run=1-0&run=1-1"]}>
      <AddressProbe />
      <GameList run={RUN} games={runGames(count)} build={build} />
    </MemoryRouter>,
  );
}
const rows = () => screen.getAllByRole("listitem").map((row) => row.textContent);
const show = (name: string | RegExp) => userEvent.click(screen.getByRole("radio", { name }));

it("tells how each game ended", () => {
  renderGames(40);

  expect(rows()[0]).toBe("Game 1Won on turn 11, damage or life lossWatch");
  expect(rows()[6]).toBe("Game 7Won on turn 9, Door to NothingnessWatch");
  expect(rows()[9]).toBe("Game 10Lost on turn 9, own cardsWatch");
  expect(rows()[19]).toBe("Game 20No win by turn 20Watch");
  expect(rows()[29]).toBe("Game 30Got stuck: no legal actionWatch");
  // Its last steps may show which card is behind it.
  expect(rows()[39]).toBe("Game 40Broke off: index out of boundsWatch");
});

it("shows only the games that are asked for, with their number", async () => {
  renderGames(40);
  expect(screen.getAllByRole("radio").map((radio) => radio.textContent)).toEqual([
    "All 40", "Won 36", "No win 1", "Own cards 1", "Problems 2",
  ]);

  await show(/^No win/);
  expect(rows()).toEqual([expect.stringContaining("Game 20")]);
  await show(/^Problems/);
  expect(rows()).toHaveLength(2);
});

it("draws fifty games at a time, and starts over with another filter", async () => {
  renderGames(5000);
  expect(rows()).toHaveLength(50);
  await userEvent.click(screen.getByRole("button", { name: "Show 50 more" }));
  expect(rows()).toHaveLength(100);

  await show(/^Won/);
  expect(rows()).toHaveLength(50);
});

it("leads to the game, and remembers the way back", async () => {
  renderGames(40);
  await show(/^Won/);
  await userEvent.click(screen.getByRole("link", { name: "Watch game 12" }));

  expect(screen.getByTestId("address")).toHaveTextContent(
    '/replay?run=1-1&game=12 {"results":"/bots?run=1-0&run=1-1","place":{"run":"1-1","game":12,"filter":"won"}}',
  );
});

it("remembers the place also for the browser's own way back", async () => {
  renderGames(40);
  await userEvent.click(screen.getByRole("link", { name: "Watch game 12" }));
  await userEvent.click(screen.getByRole("button", { name: "Browser back" }));

  expect(screen.getByTestId("address")).toHaveTextContent(
    '/bots?run=1-0&run=1-1 {"place":{"run":"1-1","game":12,"filter":"all"}}',
  );
});

it("says why a run of another version can't be watched", () => {
  renderGames(3, "a newer download");
  const [watch] = screen.getAllByRole("button", { name: /^Watch/ });

  expect(watch).toBeDisabled();
  expect(watch).toHaveAccessibleDescription("These games were played by another version of the program, so they can't be watched.");
  expect(screen.queryByRole("link", { name: /^Watch/ })).toBeNull();
});

it("offers no empty list", async () => {
  renderGames(5);
  expect(screen.getByRole("radio", { name: /^Problems/ })).toBeDisabled();
  expect(within(screen.getByRole("list")).getAllByRole("listitem")).toHaveLength(5);
});
