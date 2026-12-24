/** The setup page hands a solo game its events in the router state; the game page passes them on. */
import { cleanup, render } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { MemoryRouter, Route, Routes } from "react-router";

import type { GameProviderProps } from "../../providers/GameProvider";
import type { SoloEvent } from "../../services/soloEvents";
import { GamePage } from "../GamePage";

const provider = vi.hoisted(() => ({ props: null as GameProviderProps | null }));
vi.mock("../../providers/GameProvider", () => ({
  GameProvider: (props: GameProviderProps) => {
    provider.props = props;
    return null;
  },
}));

afterEach(cleanup);

it("passes the events of the launch to the game", () => {
  const soloEvents: SoloEvent[] = [{ kind: "boardWipe", afterTurn: 7, card: "Wrath of God" }];
  render(
    <MemoryRouter
      initialEntries={[{
        pathname: "/game/g1",
        search: "?mode=ai&difficulty=Passive&format=Commander&players=2&match=bo1",
        state: { soloEvents },
      }]}
    >
      <Routes>
        <Route path="/game/:id" element={<GamePage />} />
      </Routes>
    </MemoryRouter>,
  );

  expect(provider.props?.launchSoloEvents).toEqual(soloEvents);
});
