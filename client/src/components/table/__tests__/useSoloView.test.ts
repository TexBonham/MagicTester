import { act, renderHook } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { useGameStore } from "../../../stores/gameStore";
import { usePreferencesStore, type SoloView } from "../../../stores/preferencesStore";
import { setWindowSize } from "../../../test/helpers/windowSize";
import { useSoloView, useSoloViewSwitch } from "../useSoloView";

function setUp({ soloPractice = true, soloView = "table", width = 1536, height = 864 }: {
  soloPractice?: boolean; soloView?: SoloView; width?: number; height?: number;
} = {}) {
  act(() => {
    setWindowSize(width, height);
    useGameStore.setState({ soloPractice });
    usePreferencesStore.setState({ soloView });
  });
}

let restoreWindow: () => void;
beforeEach(() => { restoreWindow = setWindowSize(1536, 864); });
afterEach(() => act(() => {
  restoreWindow();
  useGameStore.setState(useGameStore.getInitialState(), true);
  usePreferencesStore.setState(usePreferencesStore.getInitialState(), true);
}));

describe("useSoloView", () => {
  const view = () => renderHook(() => useSoloView()).result.current;

  it("is the table for solo practice in a window that is large enough", () => {
    setUp();
    expect(view()).toBe("table");
  });

  it("is the classic board when the player prefers it", () => {
    setUp({ soloView: "classic" });
    expect(view()).toBe("classic");
  });

  it("is the classic board for every other game", () => {
    setUp({ soloPractice: false });
    expect(view()).toBe("classic");
  });

  it.each([
    [1180, 640, "table"], [1179, 640, "classic"], [1180, 639, "classic"], [2560, 600, "classic"], [900, 1400, "classic"],
  ] as const)("in a window of %i × %i: %s", (width, height, expected) => {
    setUp({ width, height });
    expect(view()).toBe(expected);
  });

  it("follows each cause while it is on screen", () => {
    setUp();
    const { result } = renderHook(() => useSoloView());

    act(() => { setWindowSize(1000, 700); });
    expect(result.current).toBe("classic");
    act(() => { setWindowSize(1536, 740); });
    expect(result.current).toBe("table");
    act(() => usePreferencesStore.getState().setSoloView("classic"));
    expect(result.current).toBe("classic");
    act(() => usePreferencesStore.getState().setSoloView("table"));
    act(() => useGameStore.setState({ soloPractice: false }));
    expect(result.current).toBe("classic");
  });
});

describe("useSoloViewSwitch", () => {
  const offered = () => renderHook(() => useSoloViewSwitch());

  it("goes to the other view and back", () => {
    setUp();
    const { result } = offered();
    expect(result.current?.to).toBe("classic");

    act(() => result.current!.switchView());
    expect(usePreferencesStore.getState().soloView).toBe("classic");
    expect(result.current?.to).toBe("table");

    act(() => result.current!.switchView());
    expect(usePreferencesStore.getState().soloView).toBe("table");
  });

  it("is not offered where it would change nothing: outside solo practice and in a small window", () => {
    setUp({ soloPractice: false });
    expect(offered().result.current).toBeNull();

    setUp({ height: 600 });
    expect(offered().result.current).toBeNull();
  });
});
