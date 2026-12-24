/** The game menu in the line of tools of the table view, instead of in the corner of the classic board. */
import { cleanup, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { ComponentProps } from "react";
import { MemoryRouter } from "react-router";
import { afterEach, expect, it, vi } from "vitest";

import { useUiStore } from "../../../stores/uiStore";
import { setWindowSize } from "../../../test/helpers/windowSize";
import { GameMenu } from "../GameMenu";

vi.mock("../../../hooks/useCardDataMeta.ts", () => ({ useCardDataMeta: () => null }));

function show(props: Partial<ComponentProps<typeof GameMenu>> = {}) {
  return render(
    <MemoryRouter>
      <GameMenu
        gameId="g" placement="inline" isAiMode={false} isOnlineMode={false} showAiHand={false}
        onToggleAiHand={vi.fn()} onSettingsClick={vi.fn()} onHelpClick={vi.fn()} {...props}
      />
    </MemoryRouter>,
  );
}
const button = () => screen.getByRole("button", { name: "Game menu" });
const list = () => screen.getByRole("button", { name: "Concede" }).closest<HTMLElement>("[data-peek-yields]")!;
/** Where the button stands on screen. */
const standAt = (rect: Partial<DOMRect>) =>
  vi.spyOn(HTMLButtonElement.prototype, "getBoundingClientRect").mockReturnValue(new DOMRect(rect.x, rect.y, rect.width, rect.height));

let restoreWindow = () => {};
afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  restoreWindow();
  useUiStore.setState({ gameMenuOpen: false });
});

it("stands where it is put, with its name on it", () => {
  const { container } = show();

  expect(button()).toHaveTextContent("Menu");
  expect(container.querySelector("[data-game-menu-anchor]")).not.toHaveClass("fixed");
});

it("opens upward from the lower half of the window, within it, and ends at the button's right edge", async () => {
  restoreWindow = setWindowSize(1536, 740);
  standAt({ x: 1440, y: 500, width: 70, height: 32 });
  show();

  await userEvent.click(button());

  expect(list()).toHaveClass("fixed");
  expect(list()).toHaveStyle({ bottom: "244px", right: "26px", maxHeight: "488px" });
});

it("opens downward from the upper half", async () => {
  restoreWindow = setWindowSize(1536, 740);
  standAt({ x: 1440, y: 100, width: 70, height: 32 });
  show();

  await userEvent.click(button());

  expect(list()).toHaveStyle({ top: "136px", right: "26px", maxHeight: "596px" });
});

it("offers no game log where nothing opens one", async () => {
  show();
  await userEvent.click(button());
  expect(screen.queryByRole("button", { name: /game log/i })).toBeNull();
  // Nor a heading for layouts that aren't there.
  expect(screen.queryByText("View")).toBeNull();
  expect(screen.getByText("Tools")).toBeInTheDocument();

  cleanup();
  useUiStore.setState({ gameMenuOpen: false });
  const onToggleGameLog = vi.fn();
  show({ onToggleGameLog, logPanelOpen: true });
  await userEvent.click(button());
  await userEvent.click(screen.getByRole("button", { name: "Close Game Log" }));
  expect(onToggleGameLog).toHaveBeenCalledOnce();
});

it("closes on a click elsewhere", async () => {
  show();
  await userEvent.click(button());

  await userEvent.click(document.body);

  expect(screen.queryByRole("button", { name: "Concede" })).toBeNull();
});
