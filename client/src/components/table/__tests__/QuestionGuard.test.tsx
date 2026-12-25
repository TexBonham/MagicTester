/** A press that was begun on one question doesn't answer another. */
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";

import type { WaitingFor } from "../../../adapter/types";
import { useGameStore } from "../../../stores/gameStore";
import { QuestionGuard } from "../QuestionGuard";

afterEach(() => {
  cleanup();
  useGameStore.getState().reset();
});

const PAYMENT: WaitingFor = { type: "ManaPayment", data: { player: 0 } };
const TARGET = { type: "TriggerTargetSelection", data: { player: 0 } } as unknown as WaitingFor;

it.each([
  ["of a payment counts, when a land that was clicked before it is tapped meanwhile", PAYMENT, 1],
  ["of a target is dropped, when the next target is asked for meanwhile", TARGET, 0],
])("a press on the answer %s", (_name, waitingFor, times) => {
  useGameStore.setState({ waitingFor });
  const answer = vi.fn();
  render(<QuestionGuard><button onClick={answer}>Answer</button></QuestionGuard>);
  const button = screen.getByRole("button", { name: "Answer" });

  fireEvent.pointerDown(button);
  // Each board that comes has a question object of its own.
  act(() => useGameStore.setState({ waitingFor: structuredClone(waitingFor) }));
  fireEvent.click(button, { detail: 1 });

  expect(answer).toHaveBeenCalledTimes(times);
});
