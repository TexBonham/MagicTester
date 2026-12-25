/** The view of solo games, and the animation speed that is kept aside while the table view is shown. */
import { beforeEach, describe, expect, it, vi } from "vitest";

import { animationSpeedSetting, usePreferencesStore } from "../preferencesStore";

const KEY = "phase-preferences";
const store = usePreferencesStore;
const stored = () => JSON.parse(localStorage.getItem(KEY)!) as { version: number; state: Record<string, unknown> };
const reload = (state: Record<string, unknown>) => {
  localStorage.setItem(KEY, JSON.stringify({ version: 43, state }));
  return store.persist.rehydrate();
};

beforeEach(() => {
  localStorage.clear();
  store.setState(store.getInitialState(), true);
});

describe("soloView", () => {
  it("is the table for a new player and for one whose saved settings do not name it", async () => {
    expect(store.getInitialState().soloView).toBe("table");

    await reload({ cardSize: "large" });

    expect(store.getState()).toMatchObject({ cardSize: "large", soloView: "table" });
  });

  it("is remembered under the version that is already in use", async () => {
    store.getState().setSoloView("classic");
    expect(stored()).toMatchObject({ version: 43, state: { soloView: "classic" } });

    await reload({ soloView: "classic" });

    expect(store.getState().soloView).toBe("classic");
  });

  it.each(["wide", null, 3])("reads a damaged value (%s) as the table", async (soloView) => {
    await reload({ soloView });

    expect(store.getState().soloView).toBe("table");
  });
});

describe("the animation speed while animations are stopped", () => {
  const { stopAnimations, resumeAnimations, setAnimationSpeedMultiplier, resetPacing, resetAllPreferences } = store.getState();
  const speeds = () => ({ inUse: store.getState().animationSpeedMultiplier, setting: animationSpeedSetting(store.getState()) });

  it("is 0 in use, and neither the setting nor its stored copy changes", () => {
    setAnimationSpeedMultiplier(0.5);

    stopAnimations();
    expect(speeds()).toEqual({ inUse: 0, setting: 0.5 });
    // Any other setting that is saved meanwhile stores all of them.
    store.getState().setCardSize("large");
    expect(stored().state).toMatchObject({ animationSpeedMultiplier: 0.5, cardSize: "large" });
    expect(stored().state).not.toHaveProperty("keptAnimationSpeed");

    resumeAnimations();
    expect(speeds()).toEqual({ inUse: 0.5, setting: 0.5 });
  });

  it("stays 0 when the player changes the setting, which counts again afterwards", () => {
    stopAnimations();
    setAnimationSpeedMultiplier(1.5);
    expect(speeds()).toEqual({ inUse: 0, setting: 1.5 });
    expect(stored().state.animationSpeedMultiplier).toBe(1.5);

    resetPacing();
    expect(speeds()).toEqual({ inUse: 0, setting: 1 });

    setAnimationSpeedMultiplier(0.25);
    resetAllPreferences();
    expect(speeds()).toEqual({ inUse: 0, setting: 1 });

    resumeAnimations();
    expect(speeds()).toEqual({ inUse: 1, setting: 1 });
  });

  it("keeps a setting that is loaded meanwhile, as cloud sync does", async () => {
    stopAnimations();

    await reload({ animationSpeedMultiplier: 0.75 });

    expect(speeds()).toEqual({ inUse: 0, setting: 0.75 });
    resumeAnimations();
    expect(speeds()).toEqual({ inUse: 0.75, setting: 0.75 });
  });

  // A write stores every setting as this tab knows it, and a tab doesn't hear what another one saves.
  it("leaves alone what another tab saved, before and after", async () => {
    vi.resetModules();
    const { usePreferencesStore: otherTab } = await import("../preferencesStore");
    otherTab.getState().setCardSize("large");
    otherTab.getState().setSoloView("classic");
    otherTab.getState().setAnimationSpeedMultiplier(0.25);
    const saved = stored();
    expect(saved.state).toMatchObject({ animationSpeedMultiplier: 0.25, cardSize: "large", soloView: "classic" });

    stopAnimations();
    expect(stored()).toEqual(saved);
    resumeAnimations();
    expect(stored()).toEqual(saved);
  });

  // The table view stops the animations while it is being drawn, and a write that finds no room throws.
  it("is stopped and resumed although the browser has no storage space left", () => {
    setAnimationSpeedMultiplier(0.5);
    const full = vi.spyOn(localStorage, "setItem").mockImplementation(() => {
      throw new DOMException("", "QuotaExceededError");
    });
    try {
      stopAnimations();
      expect(speeds()).toEqual({ inUse: 0, setting: 0.5 });
      resumeAnimations();
      expect(speeds()).toEqual({ inUse: 0.5, setting: 0.5 });
    } finally {
      full.mockRestore();
    }
  });

  it("can be stopped or resumed twice", () => {
    setAnimationSpeedMultiplier(0.5);
    stopAnimations();
    stopAnimations();
    resumeAnimations();
    resumeAnimations();

    expect(speeds()).toEqual({ inUse: 0.5, setting: 0.5 });
  });
});
