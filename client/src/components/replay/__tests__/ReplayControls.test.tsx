import { cleanup, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, expect, it, vi } from "vitest";

import { useReplayStore } from "../../../stores/replayStore";
import { ReplayControls } from "../ReplayControls";

const initial = useReplayStore.getState();
afterEach(() => {
  cleanup();
  useReplayStore.setState(initial, true);
});

function renderAt(currentIndex: number, turnSteps: number[]) {
  const nextTurn = vi.fn(async () => {});
  const previousTurn = vi.fn(async () => {});
  useReplayStore.setState({ totalActions: 9, currentIndex, turnSteps, nextTurn, previousTurn });
  render(<ReplayControls />);
  return { nextTurn, previousTurn };
}

it("steps by turn where the replay knows its turns", async () => {
  const { nextTurn, previousTurn } = renderAt(4, [2, 4, 7]);

  await userEvent.click(screen.getByRole("button", { name: "Next turn" }));
  await userEvent.click(screen.getByRole("button", { name: "Previous turn" }));

  expect(nextTurn).toHaveBeenCalledOnce();
  expect(previousTurn).toHaveBeenCalledOnce();
});

it("ends at the first and at the last turn", () => {
  renderAt(0, [2, 4, 7]);
  expect(screen.getByRole("button", { name: "Previous turn" })).toBeDisabled();
  cleanup();

  renderAt(8, [2, 4, 7]);
  expect(screen.getByRole("button", { name: "Next turn" })).toBeDisabled();
});

it("offers no turns where the replay doesn't know them", () => {
  renderAt(4, []);

  expect(screen.queryByRole("button", { name: "Next turn" })).toBeNull();
  expect(screen.getByRole("button", { name: "Step forward" })).toBeEnabled();
});
