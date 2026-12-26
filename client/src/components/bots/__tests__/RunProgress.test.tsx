import { cleanup, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { RunRefusedError, type RunHeader } from "../../../services/botRuns";
import { runHeader } from "../../../test/helpers/fakeBotLab";
import { RunProgress } from "../RunProgress";

afterEach(cleanup);

function renderProgress(changes: Partial<RunHeader> = {}, onStop = vi.fn(async () => {})) {
  const run = runHeader({ state: "Running", finished: 137, seconds_left: 170, ...changes });
  render(<RunProgress run={run} takesFocus={false} onFocusTaken={vi.fn()} onStop={onStop} />);
  return onStop;
}

describe("RunProgress", () => {
  it.each([
    [null, "Working out the time left…"],
    [0, "Less than a minute left"],
    [59, "Less than a minute left"],
    [60, "About 1 minute left"],
    [170, "About 3 minutes left"],
    [3_580, "About 1 h 0 min left"],
    [6_600, "About 1 h 50 min left"],
  ])("puts %s seconds in words", (seconds_left, text) => {
    renderProgress({ seconds_left });

    expect(screen.getByText(text)).toBeInTheDocument();
  });

  it("gives the bar its numbers and a text", () => {
    renderProgress({ finished: 1200, games: 5000 });
    const bar = screen.getByRole("progressbar", { name: "Goblins" });

    expect(bar).toHaveAttribute("aria-valuenow", "1200");
    expect(bar).toHaveAttribute("aria-valuemax", "5000");
    expect(bar).toHaveAttribute("aria-valuetext", "Game 1,200 of 5,000");
  });

  it("asks once to stop, also when it takes a while", async () => {
    const onStop = renderProgress({}, vi.fn(() => new Promise<void>(() => {})));
    await userEvent.click(screen.getByRole("button", { name: "Stop" }));

    expect(screen.getByRole("button", { name: "Stopping…" })).toBeDisabled();
    expect(onStop).toHaveBeenCalledOnce();
  });

  it("says when it couldn't be stopped, and lets the player try again", async () => {
    renderProgress({}, vi.fn(async () => { throw new Error("500"); }));
    await userEvent.click(screen.getByRole("button", { name: "Stop" }));

    expect(await screen.findByRole("alert")).toHaveTextContent("The run couldn't be stopped. Try again.");
    expect(screen.getByRole("button", { name: "Stop" })).toBeEnabled();
  });

  it.each([
    ["StillRunning", "Another window of the program is playing this run."],
    ["Unreadable", "This version can't read this run."],
  ] as const)("says why it isn't stopped: %s", async (reason, text) => {
    renderProgress({}, vi.fn(async () => { throw new RunRefusedError(reason); }));
    await userEvent.click(screen.getByRole("button", { name: "Stop" }));

    expect(await screen.findByRole("alert")).toHaveTextContent(text);
  });
});
