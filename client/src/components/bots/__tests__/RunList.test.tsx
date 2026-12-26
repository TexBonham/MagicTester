import { cleanup, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router";
import { afterEach, describe, expect, it, vi } from "vitest";

import type { ListedRun, RunHeader } from "../../../services/botRuns";
import { UNREADABLE, runHeader } from "../../../test/helpers/fakeBotLab";
import { RunList } from "../RunList";

afterEach(cleanup);

const numbered = (count: number) =>
  Array.from({ length: count }, (_, i) => runHeader({ id: `20261225-10150${i}-1`, deck_name: `Deck ${i + 1}` }));

function renderList(runs: ListedRun[], onDelete = vi.fn(async () => {})) {
  const onCompare = vi.fn();
  render(
    <MemoryRouter>
      <RunList runs={runs} onDelete={onDelete} onCompare={onCompare} />
    </MemoryRouter>,
  );
  return { onCompare, onDelete };
}
const rows = () => within(screen.getByRole("list", { name: "Earlier runs" })).getAllByRole("listitem");

describe("RunList", () => {
  it("shows the deck, the date, the games, the opponents, the events and the typical win", () => {
    renderList([runHeader({
      opponents: 2,
      games: 5000,
      finished: 5000,
      events: [
        { after_turn: 5, card: "Wrath of God", aim: "BestTarget" },
        { after_turn: 0, card: "Counterspell", aim: "BestTarget", timing: "InResponse" },
      ],
    })]);
    const [row] = rows();

    expect(row).toHaveTextContent("Goblins");
    expect(row).toHaveTextContent(new Date("2026-12-25T10:15:00Z").toLocaleString("en", { dateStyle: "medium", timeStyle: "short" }));
    expect(row).toHaveTextContent("5,000 games");
    expect(row).toHaveTextContent("2 opponents");
    expect(row).toHaveTextContent("Typical win: turn 7");
    expect(row).toHaveTextContent("After your turn 5: Wrath of God");
    expect(row).toHaveTextContent("From the start: Counterspell on your next spell");
  });

  it("says when most games had no win", () => {
    renderList([runHeader({ typical_win: null, turn_limit: 15 })]);

    expect(rows()[0]).toHaveTextContent("Typical win: none by turn 15");
  });

  it("says nothing about a win when every game had a problem", () => {
    renderList([runHeader({ typical_win: null, counted: 0 }), runHeader({ id: "2" }), runHeader({ id: "3" })]);

    expect(rows()[0]).toHaveTextContent("500 games");
    expect(rows()[0]).not.toHaveTextContent("Typical win");
    expect(within(rows()[0]).queryByRole("checkbox")).toBeNull();
    expect(screen.getAllByRole("checkbox")).toHaveLength(2);
  });

  it("says nothing about a win when no game was finished", () => {
    renderList([runHeader({ state: "Stopped", finished: 0, typical_win: null })]);

    expect(rows()[0]).toHaveTextContent("0 of 500 games (stopped)");
    expect(rows()[0]).not.toHaveTextContent("Typical win");
    expect(within(rows()[0]).queryByRole("checkbox")).toBeNull();
  });

  it("offers to compare exactly two", async () => {
    const { onCompare } = renderList(numbered(3));
    const compare = screen.getByRole("button", { name: "Compare" });
    const [first, second, third] = screen.getAllByRole("checkbox");
    expect(compare).toBeDisabled();

    await userEvent.click(first);
    expect(compare).toBeDisabled();
    await userEvent.click(third);
    expect(compare).toBeEnabled();
    expect(second).toBeDisabled();

    await userEvent.click(first);
    expect(second).toBeEnabled();
    await userEvent.click(second);
    await userEvent.click(compare);

    expect(onCompare).toHaveBeenCalledExactlyOnceWith("20261225-101502-1", "20261225-101501-1");
  });

  it("offers no comparison of a single run", () => {
    renderList(numbered(1));

    expect(screen.queryByRole("checkbox")).toBeNull();
    expect(screen.queryByRole("button", { name: "Compare" })).toBeNull();
  });

  it("forgets a picked run that is deleted", async () => {
    const [first, second, third] = numbered(3);
    const props = { onDelete: async () => {}, onCompare: vi.fn() };
    const list = (runs: RunHeader[]) => <MemoryRouter><RunList runs={runs} {...props} /></MemoryRouter>;
    const { rerender } = render(list([first, second, third]));
    await userEvent.click(screen.getAllByRole("checkbox")[0]);
    await userEvent.click(screen.getAllByRole("checkbox")[1]);

    rerender(list([second, third]));

    expect(screen.getByRole("button", { name: "Compare" })).toBeDisabled();
    expect(screen.getAllByRole("checkbox")[1]).toBeEnabled();
  });

  it("shows the latest three first, and all when asked", async () => {
    renderList(numbered(7));
    expect(rows()).toHaveLength(3);

    await userEvent.click(screen.getByRole("button", { name: "Show all 7 runs" }));

    expect(rows()).toHaveLength(7);
    expect(screen.queryByRole("button", { name: /^Show all/ })).toBeNull();
  });

  it("keeps a picked run in sight when newer ones come", async () => {
    const runs = numbered(4);
    const props = { onDelete: async () => {}, onCompare: vi.fn() };
    const list = (shown: RunHeader[]) => <MemoryRouter><RunList runs={shown} {...props} /></MemoryRouter>;
    const { rerender } = render(list(runs.slice(1)));
    await userEvent.click(within(rows()[2]).getByRole("checkbox"));
    await userEvent.click(within(rows()[1]).getByRole("checkbox"));

    rerender(list(runs));

    expect(rows()).toHaveLength(4);
    expect(within(rows()[3]).getByRole("checkbox")).toBeChecked();
  });

  it("says when a run couldn't be deleted", async () => {
    renderList(numbered(1), vi.fn(async () => { throw new Error("409"); }));
    await userEvent.click(screen.getByRole("button", { name: /^Delete/ }));
    await userEvent.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Delete" }));

    expect(await screen.findByRole("alert")).toHaveTextContent("The run couldn't be deleted. Try again.");
  });

  it("offers nothing but to delete a run that this version can't read", async () => {
    const { onDelete } = renderList([...numbered(1), UNREADABLE, runHeader({ id: "1" })]);
    const date = new Date(UNREADABLE.started).toLocaleString("en", { dateStyle: "medium", timeStyle: "short" });
    const row = rows()[1];

    expect(row).toHaveTextContent(date);
    expect(row).toHaveTextContent("This version can't read this run.");
    expect(within(row).queryByRole("checkbox")).toBeNull();
    expect(within(row).queryByRole("link")).toBeNull();
    expect(screen.getAllByRole("checkbox")).toHaveLength(2);

    await userEvent.click(within(row).getByRole("button", { name: `Delete ${date}` }));
    const question = await screen.findByRole("alertdialog");
    expect(question).toHaveTextContent(date);
    await userEvent.click(within(question).getByRole("button", { name: "Delete" }));
    expect(onDelete).toHaveBeenCalledExactlyOnceWith(UNREADABLE.id);
  });

  it("names each control after its run", () => {
    renderList(numbered(2));

    for (const row of rows()) {
      const name = within(row).getByRole("heading").textContent!;
      expect(within(row).getByRole("checkbox")).toHaveAccessibleName(expect.stringContaining(name));
      expect(within(row).getByRole("link")).toHaveAccessibleName(expect.stringContaining(name));
      expect(within(row).getByRole("button")).toHaveAccessibleName(expect.stringContaining(name));
    }
  });
});
