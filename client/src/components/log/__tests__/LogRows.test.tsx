import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import type { GameLogEntry } from "../../../adapter/types.ts";
import { useUiStore } from "../../../stores/uiStore.ts";
import { timelineRows } from "../../../viewmodel/logFormatting.ts";
import { LogTimeline } from "../LogRows.tsx";

function entry(seq: number, overrides: Partial<GameLogEntry>): GameLogEntry {
  return {
    seq, turn: 3, phase: "PreCombatMain", category: "Stack",
    segments: [{ type: "Text", value: `event ${seq}` }],
    presentation: { importance: "Essential", tone: "Neutral", boundary: "None", visibility: "Public" },
    ...overrides,
  };
}
const boundary = (seq: number, kind: "Turn" | "Phase", text: string) => entry(seq, {
  category: "Turn", segments: [{ type: "Text", value: text }],
  presentation: { importance: "Context", tone: "Neutral", boundary: kind, visibility: "Public" },
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

describe("LogTimeline", () => {
  it("draws the entries in order, with one line where a turn or step with entries begins", () => {
    const { container } = render(
      <LogTimeline rows={timelineRows([boundary(1, "Turn", "Turn 3: You"), boundary(2, "Phase", "main"), entry(3, {}), entry(4, {}), boundary(5, "Phase", "combat")], false)} />,
    );

    expect([...container.children].map((row) => row.textContent)).toEqual([
      "Turn 3: You · Main Phase 1",
      expect.stringContaining("event 3"),
      expect.stringContaining("event 4"),
    ]);
    expect(container.querySelector("[data-boundary]")).toHaveAttribute("data-boundary", "Turn");
  });

  it("shows the card behind a name", () => {
    const inspect = vi.fn();
    useUiStore.setState({ inspectObjectSticky: inspect });
    render(<LogTimeline rows={timelineRows([entry(1, { segments: [{ type: "CardName", value: { name: "Forest", object_id: 12 } }] })], false)} />);
    fireEvent.click(screen.getByRole("button", { name: "Forest" }));

    expect(inspect.mock.calls[0].slice(0, 4)).toEqual([12, "Forest", "cursor", "Forest"]);
  });

  it("says each entry's category to a screen reader, and shows it only when asked", () => {
    const { container, rerender } = render(<LogTimeline rows={timelineRows([entry(1, {})], false)} />);
    const label = () => within(container).getByText(/^Stack/);
    expect(label()).toHaveClass("sr-only");
    rerender(<LogTimeline rows={timelineRows([entry(1, {})], false)} categories="shown" />);
    expect(label()).not.toHaveClass("sr-only");
  });
});
