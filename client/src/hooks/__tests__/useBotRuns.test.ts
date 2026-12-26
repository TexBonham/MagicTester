import { act, cleanup, renderHook, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";

import { FakeBotLab, runHeader } from "../../test/helpers/fakeBotLab";
import { useBotRuns } from "../useBotRuns";

let lab: FakeBotLab;
beforeEach(() => {
  lab = new FakeBotLab();
  vi.stubGlobal("fetch", lab.fetch);
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

it("doesn't bring a deleted run back with an answer from before", async () => {
  lab.runs = [runHeader()];
  const { result } = renderHook(useBotRuns);
  await waitFor(() => expect(result.current.runs).toHaveLength(1));

  // The page is seen again: the list is read, but its answer is slow.
  let arrive = () => {};
  vi.stubGlobal("fetch", async (path: string, init?: RequestInit) => {
    const answer = await lab.fetch(path, init);
    if (init?.method === "GET") await new Promise<void>((resolve) => { arrive = resolve; });
    return answer;
  });
  act(() => void document.dispatchEvent(new Event("visibilitychange")));
  await act(() => result.current.remove(lab.runs[0].id));
  expect(result.current.runs).toEqual([]);
  await act(async () => arrive());

  expect(result.current.runs).toEqual([]);
});

it("asks for the build again when the program was started anew", async () => {
  const { result } = renderHook(useBotRuns);
  await waitFor(() => expect(result.current.lab?.build).toBe(lab.lab.build));

  lab.closed = true;
  act(() => void document.dispatchEvent(new Event("visibilitychange")));
  await waitFor(() => expect(result.current.connection).toBe("closed"));
  lab.closed = false;
  lab.lab = { ...lab.lab, build: "a newer download" };

  await waitFor(() => expect(result.current.lab?.build).toBe("a newer download"), { timeout: 3000 });
  expect(result.current.connection).toBe("open");
});

it("says when the program can't read its runs, and keeps what was known", async () => {
  lab.runs = [runHeader()];
  const { result } = renderHook(useBotRuns);
  await waitFor(() => expect(result.current.runs).toHaveLength(1));

  vi.stubGlobal("fetch", async () => new Response(null, { status: 500 }));
  act(() => void document.dispatchEvent(new Event("visibilitychange")));

  await waitFor(() => expect(result.current.connection).toBe("unreadable"));
  expect(result.current.runs).toHaveLength(1);
});
