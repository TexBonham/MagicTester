import { cleanup, renderHook, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";

import { FakeBotLab, runHeader } from "../../test/helpers/fakeBotLab";
import { useBotRuns } from "../useBotRuns";
import { useRunResults } from "../useRunResults";

let lab: FakeBotLab;
let seen: DocumentVisibilityState;
beforeEach(() => {
  lab = new FakeBotLab();
  vi.stubGlobal("fetch", lab.fetch);
  seen = "visible";
  vi.spyOn(document, "visibilityState", "get").mockImplementation(() => seen);
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

const useOpened = (ids: readonly string[]) => useRunResults(ids, useBotRuns()).results;

it("reads the results also when the player looks at another tab before they are there", async () => {
  const header = runHeader();
  lab.runs = [header];
  vi.stubGlobal("fetch", (path: string, init?: RequestInit) => {
    seen = "hidden";
    return lab.fetch(path, init);
  });

  const { result } = renderHook(() => useOpened([header.id]));

  await waitFor(() => expect(result.current.status).toBe("read"));
});

it("doesn't read a going run again and again while nobody looks", async () => {
  const header = runHeader({ state: "Running", finished: 60 });
  lab.runs = [header];
  const reads = () => lab.requests.filter((request) => request === `GET /solo/bots/runs/${header.id}`).length;
  vi.useFakeTimers({ shouldAdvanceTime: true });
  const { result } = renderHook(() => useOpened([header.id]));
  await waitFor(() => expect(result.current.status).toBe("read"));
  expect(reads()).toBe(1);

  seen = "hidden";
  await vi.advanceTimersByTimeAsync(9500);
  expect(reads()).toBe(1);

  seen = "visible";
  await vi.advanceTimersByTimeAsync(3000);
  expect(reads()).toBe(2);
});

it("asks again when only the results got no answer", async () => {
  const header = runHeader();
  lab.runs = [header];
  let lost = 1;
  vi.stubGlobal("fetch", (path: string, init?: RequestInit) =>
    path.endsWith(header.id) && lost-- > 0 ? Promise.reject(new TypeError("Failed to fetch")) : lab.fetch(path, init));

  const { result } = renderHook(() => useOpened([header.id]));

  await waitFor(() => expect(result.current.status).toBe("read"), { timeout: 4500 });
});
