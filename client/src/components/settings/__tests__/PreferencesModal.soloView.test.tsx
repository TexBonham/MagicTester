import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { useGameStore } from "../../../stores/gameStore";
import { animationSpeedSetting, usePreferencesStore } from "../../../stores/preferencesStore";
import { setWindowSize } from "../../../test/helpers/windowSize";
import { PreferencesModal } from "../PreferencesModal";

vi.mock("../../../services/backup", () => ({ downloadBackup: vi.fn(), importBackupFromFile: vi.fn() }));

const store = usePreferencesStore;
afterEach(() => {
  cleanup();
  act(() => {
    useGameStore.setState({ soloPractice: false });
    store.setState(store.getInitialState(), true);
  });
});

describe("the view of solo games in the settings", () => {
  it("is the table unless the player picks the classic board", () => {
    render(<PreferencesModal onClose={vi.fn()} initialTab="visual" />);
    const group = within(screen.getByText("Solo games").parentElement!);
    expect(group.getByRole("button", { name: "Table view" })).toHaveClass("bg-sky-500/80");

    fireEvent.click(group.getByRole("button", { name: "Classic board" }));
    expect(store.getState().soloView).toBe("classic");
    expect(group.getByRole("button", { name: "Classic board" })).toHaveClass("bg-sky-500/80");

    fireEvent.click(group.getByRole("button", { name: "Table view" }));
    expect(store.getState().soloView).toBe("table");
  });

  it("leaves out the layout of the classic board while the table is on screen", () => {
    const restoreWindow = setWindowSize(1536, 864);
    act(() => useGameStore.setState({ soloPractice: true }));
    render(<PreferencesModal onClose={vi.fn()} initialTab="visual" />);
    expect(screen.queryByRole("button", { name: /^Customize layout/ })).toBeNull();

    act(() => store.getState().setSoloView("classic"));
    expect(screen.getByRole("button", { name: /^Customize layout/ })).toBeInTheDocument();
    act(() => restoreWindow());
  });
});

describe("the animation speed in the settings during a game in the table view", () => {
  it("is the player's own, and can be changed for the classic board", () => {
    act(() => {
      store.getState().setAnimationSpeedMultiplier(0.5);
      store.getState().stopAnimations();
    });
    render(<PreferencesModal onClose={vi.fn()} initialTab="combat" />);
    const slider = screen.getAllByRole<HTMLInputElement>("slider")[0];
    // The slider runs the other way: faster is further right.
    const speed = () => Number(slider.max) - Number(slider.value);
    expect(speed()).toBe(0.5);

    fireEvent.change(slider, { target: { value: String(Number(slider.max) - 1) } });

    expect(speed()).toBe(1);
    expect(animationSpeedSetting(store.getState())).toBe(1);
    expect(store.getState().animationSpeedMultiplier).toBe(0);
  });
});
