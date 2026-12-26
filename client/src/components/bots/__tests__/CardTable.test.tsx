import { cleanup, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, expect, it } from "vitest";

import { SUMMARY } from "../../../test/helpers/fakeBotLab";
import { CardTable } from "../CardTable";

afterEach(cleanup);

const rows = () => screen.getAllByRole("row").slice(1).map((row) =>
  [within(row).getByRole("rowheader"), ...within(row).getAllByRole("cell")].map((cell) => cell.textContent));
const names = () => rows().map(([name]) => name);
const sortBy = (name: string) => userEvent.click(screen.getByRole("button", { name }));

it("shows how often each card was drawn and played, and when", () => {
  render(<CardTable cards={SUMMARY.cards} />);

  expect(rows()[1]).toEqual(["Goblin Guide", "40", "38", "3.3"]);
  expect(rows()[0]).toEqual(["Counterspell", "18", "0", "–"]);
});

it("sorts by each column, and the other way round at the second press", async () => {
  render(<CardTable cards={SUMMARY.cards} />);
  await sortBy("Drawn");
  expect(names()).toEqual(["Krenko, Mob Boss", "Mountain", "Goblin Guide", "Siege-Gang Commander", "Counterspell", "Shatterstorm"]);
  await sortBy("Drawn");
  expect(names()[0]).toBe("Shatterstorm");
  expect(screen.getByRole("columnheader", { name: "Drawn" })).toHaveAttribute("aria-sort", "ascending");

  await sortBy("Average turn");
  expect(names()).toEqual(["Mountain", "Goblin Guide", "Krenko, Mob Boss", "Siege-Gang Commander", "Shatterstorm", "Counterspell"]);
  await sortBy("Average turn");
  // Never played has no turn, so it stays last.
  expect(names()).toEqual(["Shatterstorm", "Siege-Gang Commander", "Krenko, Mob Boss", "Goblin Guide", "Mountain", "Counterspell"]);
});

it("shows ten cards, and all when asked", async () => {
  const cards = Array.from({ length: 64 }, (_, i) => ({ ...SUMMARY.cards[1], card: `Card ${i}` }));
  render(<CardTable cards={cards} />);
  expect(rows()).toHaveLength(10);

  await userEvent.click(screen.getByRole("button", { name: "Show all 64 cards" }));
  expect(rows()).toHaveLength(64);
});
