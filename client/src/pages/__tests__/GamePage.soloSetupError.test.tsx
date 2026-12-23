/** A game that cannot start sends the player back to the setup it was started from, with the reason. */
import { act, cleanup, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { MemoryRouter, Route, Routes, useLocation } from "react-router";

import type { GameProviderProps } from "../../providers/GameProvider";
import { GamePage } from "../GamePage";

const provider = vi.hoisted(() => ({ props: null as GameProviderProps | null }));
vi.mock("../../providers/GameProvider", () => ({
  GameProvider: (props: GameProviderProps) => {
    provider.props = props;
    return null;
  },
}));

function SetupProbe() {
  const { pathname, search, state } = useLocation();
  return <div data-testid="setup">{JSON.stringify({ to: pathname + search, state })}</div>;
}

function rejectedStart(query: string): unknown {
  render(
    <MemoryRouter initialEntries={[`/game/g1?${query}`]}>
      <Routes>
        <Route path="/game/:id" element={<GamePage />} />
        <Route path="/setup" element={<SetupProbe />} />
      </Routes>
    </MemoryRouter>,
  );
  act(() => provider.props?.onNoDeck?.("Deck rejected"));
  return JSON.parse(screen.getByTestId("setup").textContent ?? "");
}

afterEach(cleanup);

describe("GamePage — a game that does not start", () => {
  it("returns a solo game to solo practice", () => {
    expect(rejectedStart("mode=ai&difficulty=Passive&format=Commander&players=2&match=bo1")).toEqual({
      to: "/setup?solo=1",
      state: { setupError: "Deck rejected" },
    });
  });

  it("returns a normal AI game to the standard setup", () => {
    expect(rejectedStart("mode=ai&difficulty=Medium&format=Commander&players=2&match=bo1")).toEqual({
      to: "/setup",
      state: { setupError: "Deck rejected" },
    });
  });
});
