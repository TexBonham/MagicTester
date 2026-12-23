import { cleanup, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { SoloPracticePanel } from "../SoloPracticePanel";

afterEach(cleanup);

function renderPanel(props: Partial<Parameters<typeof SoloPracticePanel>[0]> = {}) {
  const onStart = vi.fn();
  render(
    <SoloPracticePanel
      deckName="Goblins"
      deckProblem={null}
      startingLife={40}
      loading={false}
      onStart={onStart}
      {...props}
    />,
  );
  return { onStart, start: screen.getByRole("button", { name: "Start Practice" }) };
}

describe("SoloPracticePanel", () => {
  it("shows the chosen deck and what the opponents do", () => {
    renderPanel();

    expect(screen.getByText("Goblins")).toBeInTheDocument();
    expect(screen.getByText(/do nothing else/)).toHaveTextContent("40 life");
  });

  it("starts against one opponent unless another count is picked", async () => {
    const { onStart, start } = renderPanel();

    expect(screen.getAllByRole("radio").map((radio) => radio.textContent)).toEqual(["1", "2", "3"]);
    expect(screen.getByRole("radio", { name: "1" })).toBeChecked();
    await userEvent.click(start);

    expect(onStart).toHaveBeenCalledExactlyOnceWith(1);
  });

  it("starts against the picked number of opponents", async () => {
    const { onStart, start } = renderPanel();

    await userEvent.click(screen.getByRole("radio", { name: "3" }));
    expect(screen.getByRole("radio", { name: "3" })).toBeChecked();
    expect(screen.getByRole("radio", { name: "1" })).not.toBeChecked();
    await userEvent.click(start);

    expect(onStart).toHaveBeenCalledExactlyOnceWith(3);
  });

  it("cannot start without a deck", async () => {
    const { onStart, start } = renderPanel({ deckName: null });

    expect(screen.getByText("Select a deck")).toBeInTheDocument();
    expect(start).toBeDisabled();
    await userEvent.click(start);
    expect(onStart).not.toHaveBeenCalled();
  });

  it("cannot start with a deck that has a problem, and says what it is", () => {
    const { start } = renderPanel({ deckProblem: "Black Lotus is banned." });

    expect(screen.getByText("Black Lotus is banned.")).toBeInTheDocument();
    expect(start).toBeDisabled();
  });

  it("cannot start while card data loads", () => {
    const { start } = renderPanel({ loading: true });

    expect(start).toBeDisabled();
  });
});
