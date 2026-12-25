import { act, cleanup, render, screen } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";

import type { GameLogEntry } from "../../../adapter/types.ts";
import { useGameStore } from "../../../stores/gameStore.ts";
import { useUiStore } from "../../../stores/uiStore.ts";
import { buildGameState } from "../../../test/factories/gameStateFactory.ts";
import { timelineRows } from "../../../viewmodel/logFormatting.ts";
import { GameLogPanel } from "../GameLogPanel.tsx";

vi.mock("../../../viewmodel/logFormatting.ts", async (importOriginal) => {
  const actual = await importOriginal<typeof import("../../../viewmodel/logFormatting.ts")>();
  return { ...actual, timelineRows: vi.fn(actual.timelineRows) };
});

const entry = (seq: number): GameLogEntry => ({
  seq, turn: 3, phase: "PreCombatMain", category: "Stack",
  segments: [{ type: "Text", value: `event ${seq}` }],
  presentation: { importance: "Essential", tone: "Neutral", boundary: "None", visibility: "Public" },
});

afterEach(() => {
  cleanup();
  act(() => useGameStore.getState().reset());
});

it("sorts the log into rows once for each change", () => {
  act(() => {
    useGameStore.setState({ gameState: buildGameState(), logHistory: [entry(1)] });
    useUiStore.setState({ logPanelOpen: true });
  });
  render(<GameLogPanel />);
  act(() => useUiStore.setState({ logPanelOpen: true }));
  expect(screen.getByText("event 1")).toBeInTheDocument();
  vi.mocked(timelineRows).mockClear();

  act(() => useGameStore.setState({ logHistory: [entry(1), entry(2)] }));

  expect(screen.getByText("event 2")).toBeInTheDocument();
  expect(timelineRows).toHaveBeenCalledOnce();
});
