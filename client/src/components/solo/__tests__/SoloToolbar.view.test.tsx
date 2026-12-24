/** Changing between the table view and the classic board from the Solo menu. */
import { act, cleanup, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router";
import { afterEach, beforeEach, expect, it } from "vitest";

import { useGameStore } from "../../../stores/gameStore";
import { usePreferencesStore } from "../../../stores/preferencesStore";
import { gameStateFactory } from "../../../test/factories/gameStateFactory";
import { setGameStoreForTest } from "../../../test/helpers/gameStoreHelpers";
import { setWindowSize } from "../../../test/helpers/windowSize";
import { SoloToolbar } from "../SoloToolbar";

let restoreWindow: () => void;
beforeEach(() => {
  restoreWindow = setWindowSize(1536, 864);
  setGameStoreForTest({ gameState: gameStateFactory.withPlayers(0, 1).build(), soloPractice: true });
});
afterEach(() => {
  cleanup();
  act(() => {
    restoreWindow();
    useGameStore.getState().reset();
    usePreferencesStore.setState(usePreferencesStore.getInitialState(), true);
  });
});

const show = () => render(<MemoryRouter><SoloToolbar /></MemoryRouter>);
const openMenu = () => userEvent.click(screen.getByRole("button", { name: "Solo" }));

it("offers the other view, and goes to it at once", async () => {
  show();
  await openMenu();
  await userEvent.click(screen.getByRole("menuitem", { name: "Classic board" }));
  expect(usePreferencesStore.getState().soloView).toBe("classic");

  await openMenu();
  expect(screen.queryByRole("menuitem", { name: "Classic board" })).toBeNull();
  await userEvent.click(screen.getByRole("menuitem", { name: "Table view" }));
  expect(usePreferencesStore.getState().soloView).toBe("table");
});

it("doesn't offer the table in a window that is too small for it", async () => {
  act(() => { setWindowSize(1000, 700); });
  show();
  await openMenu();

  expect(screen.getByRole("menuitem", { name: "New shuffle" })).toBeInTheDocument();
  expect(screen.queryByRole("menuitem", { name: /Table view|Classic board/ })).toBeNull();
});
