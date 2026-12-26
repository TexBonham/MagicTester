import { act, cleanup, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter, Route, Routes } from "react-router";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { FakeBotLab } from "../../../../test/helpers/fakeBotLab";
import { HomeDashboard } from "../HomeDashboard";

vi.hoisted(() => {
  Object.defineProperty(globalThis, "__COVERAGE_SUMMARY_URL__", { configurable: true, value: "/coverage-summary.json" });
});
vi.mock("../../../../hooks/useCardImage", () => ({ useCardImage: () => ({ src: null, isLoading: false }) }));
vi.mock("../../../../hooks/useResumables", () => ({
  useResumables: () => ({ match: null, matchSummary: null, retainedResult: null, quickDraft: null, pod: null }),
}));
vi.mock("../../../../stores/cardDataStore", () => ({
  useCardDataStore: (selector: (state: { status: string }) => unknown) => selector({ status: "ready" }),
}));

const NAME = "Bot Testing Let a bot play your deck hundreds of times and see how it wins. Enter";

function renderHome() {
  render(
    <MemoryRouter>
      <Routes>
        <Route path="/" element={<HomeDashboard />} />
        <Route path="/bots" element={<p>The bots page</p>} />
      </Routes>
    </MemoryRouter>,
  );
}

let lab: FakeBotLab;
beforeEach(() => {
  localStorage.clear();
  lab = new FakeBotLab();
  vi.stubGlobal("fetch", lab.fetch);
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

describe("HomeDashboard's Bot Testing", () => {
  it("follows Solo Practice and opens the page, when solo-lab serves the app", async () => {
    renderHome();
    const tile = await screen.findByRole("button", { name: NAME });
    const titles = screen.getAllByRole("heading", { level: 2 }).map((title) => title.textContent);
    expect(titles.slice(titles.indexOf("Solo Practice"))[1]).toBe("Bot Testing");

    await userEvent.click(tile);

    expect(screen.getByText("The bots page")).toBeInTheDocument();
  });

  it.each([
    ["the app comes from somewhere else", () => vi.stubGlobal("fetch", async () => new Response("<!doctype html>"))],
    ["nothing answers", () => { lab.closed = true; }],
  ])("is hidden when %s", async (_, arrange) => {
    arrange();
    renderHome();
    await act(() => new Promise((resolve) => setTimeout(resolve, 20)));

    expect(screen.getByRole("button", { name: /Solo Practice/ })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /Bot Testing/ })).toBeNull();
  });
});
