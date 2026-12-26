import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, expect, it, vi } from "vitest";

import { useReplayStore } from "../../../stores/replayStore";
import { ReplayControls } from "../ReplayControls";

const initial = useReplayStore.getState();
afterEach(() => {
  cleanup();
  vi.useRealTimers();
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

it("asks only for the step at which the slider stops", () => {
  vi.useFakeTimers();
  const seek = vi.fn(async () => {});
  useReplayStore.setState({ totalActions: 90, currentIndex: 4, seek });
  render(<ReplayControls />);
  const slider = screen.getByRole("slider");
  for (const value of [10, 20, 30]) {
    fireEvent.change(slider, { target: { value: String(value) } });
    act(() => void vi.advanceTimersByTime(50));
  }

  // It follows the hand meanwhile.
  expect(slider).toHaveValue("30");
  expect(screen.getByText("Action 30 / 90")).toBeInTheDocument();
  expect(seek).not.toHaveBeenCalled();
  act(() => void vi.advanceTimersByTime(200));
  expect(seek.mock.calls).toEqual([[30]]);
});

it("says that it works on a step that takes longer than a moment", () => {
  vi.useFakeTimers();
  useReplayStore.setState({ totalActions: 90, currentIndex: 4, goal: 80 });
  render(<ReplayControls />);
  const working = screen.getByRole("status");
  expect(screen.getByRole("slider")).toHaveValue("80");
  expect(working).toBeEmptyDOMElement();
  expect(screen.getByRole("region", { name: "Replay" })).toHaveAttribute("aria-busy", "true");

  act(() => void vi.advanceTimersByTime(500));
  expect(working).toHaveTextContent("One moment…");
  act(() => useReplayStore.setState({ currentIndex: 80, goal: null }));
  expect(working).toBeEmptyDOMElement();
  expect(screen.getByText("Action 80 / 90")).toBeInTheDocument();
  expect(screen.getByRole("region", { name: "Replay" })).toHaveAttribute("aria-busy", "false");
});
