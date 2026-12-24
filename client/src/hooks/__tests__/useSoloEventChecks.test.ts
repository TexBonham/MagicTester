import { act, cleanup, renderHook, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { SoloEvent } from "../../services/soloEvents";
import { useSoloEventChecks } from "../useSoloEventChecks";

const engine = vi.hoisted(() => ({ query: vi.fn() }));
vi.mock("../../adapter/wasm-adapter", () => ({ getSharedAdapter: () => engine }));

const naming = (...cards: string[]): SoloEvent[] => cards.map((card) => ({ kind: "other", afterTurn: 5, card }));
const checksOf = (...cards: string[]) =>
  renderHook(({ events }) => useSoloEventChecks(events), { initialProps: { events: naming(...cards) } });

beforeEach(() => {
  engine.query.mockReset().mockResolvedValue("Ready");
});

afterEach(cleanup);

describe("useSoloEventChecks", () => {
  it("asks the engine about each named card and waits for the answer", async () => {
    engine.query.mockImplementation(async (_, name) => (name === "Forest" ? "CannotBeCast" : "Ready"));

    const { result } = checksOf("Wrath of God", "Forest");

    expect(result.current).toEqual(["Checking", "Checking"]);
    await waitFor(() => expect(result.current).toEqual(["Ready", "CannotBeCast"]));
    expect(engine.query).toHaveBeenCalledWith("checkScheduledEventCard", "Wrath of God", "BestTarget", "OwnTurn");
  });

  it("asks anew about a card with another aim, or one that is to answer a spell", async () => {
    engine.query.mockImplementation(async (_, __, aim, timing) =>
      (aim === "Commander" || timing === "InResponse" ? "Ready" : "OnlyAnswersSpells"));
    const own: SoloEvent = { kind: "other", afterTurn: 5, card: "Spite" };
    const { result, rerender } = renderHook(({ events }) => useSoloEventChecks(events), { initialProps: { events: [own] } });
    await waitFor(() => expect(result.current).toEqual(["OnlyAnswersSpells"]));

    rerender({ events: [{ ...own, kind: "removeCommander" }, own, { ...own, kind: "counterNextSpell" }, { ...own, kind: "boardWipe" }] });

    expect(result.current).toEqual(["Checking", "OnlyAnswersSpells", "Checking", "OnlyAnswersSpells"]);
    await waitFor(() => expect(result.current).toEqual(["Ready", "OnlyAnswersSpells", "Ready", "OnlyAnswersSpells"]));
    expect(engine.query.mock.calls).toEqual([
      ["checkScheduledEventCard", "Spite", "BestTarget", "OwnTurn"],
      ["checkScheduledEventCard", "Spite", "Commander", "OwnTurn"],
      ["checkScheduledEventCard", "Spite", "BestTarget", "InResponse"],
    ]);
  });

  it("has nothing to ask while no card is named", () => {
    expect(checksOf("", "  ").result.current).toEqual(["Empty", "Empty"]);
    expect(engine.query).not.toHaveBeenCalled();
  });

  it("asks once about a card, whoever names it and when", async () => {
    const { result, rerender } = checksOf("Wrath of God", " Wrath of God ");
    await waitFor(() => expect(result.current).toEqual(["Ready", "Ready"]));

    rerender({ events: naming("Naturalize") });
    await waitFor(() => expect(result.current).toEqual(["Ready"]));
    rerender({ events: naming("Wrath of God") });

    expect(result.current).toEqual(["Ready"]);
    expect(engine.query.mock.calls.map(([, name]) => name)).toEqual(["Wrath of God", "Naturalize"]);
  });

  it("does not take the answer for one card as the answer for another", async () => {
    let answerFirst!: (check: string) => void;
    engine.query.mockImplementation((_, name) =>
      name === "Rath of God" ? new Promise((resolve) => { answerFirst = resolve; }) : Promise.resolve("Ready"));

    const { result, rerender } = checksOf("Rath of God");
    await waitFor(() => expect(engine.query).toHaveBeenCalled());
    rerender({ events: naming("Wrath of God") });
    await waitFor(() => expect(result.current).toEqual(["Ready"]));
    await act(async () => answerFirst("Unknown"));

    expect(result.current).toEqual(["Ready"]);
  });

  it("says when the engine gave no answer", async () => {
    engine.query.mockRejectedValue(new Error("engine lost"));

    const { result } = checksOf("Wrath of God");

    await waitFor(() => expect(result.current).toEqual(["Failed"]));
  });

  describe("while the player types", () => {
    beforeEach(() => vi.useFakeTimers());
    afterEach(() => vi.useRealTimers());

    const pass = (ms: number) => act(() => vi.advanceTimersByTimeAsync(ms));

    it("asks only about the name that is left alone, and reports nothing before", async () => {
      engine.query.mockImplementation(async (_, name) => (name === "Wrath" ? "Ready" : "Unknown"));
      const { result, rerender } = checksOf("W");
      const seen: string[] = [];
      for (const typed of ["Wr", "Wra", "Wrat", "Wrath"]) {
        await pass(250);
        seen.push(...result.current);
        rerender({ events: naming(typed) });
        seen.push(...result.current);
      }
      await pass(299);

      expect(engine.query).not.toHaveBeenCalled();
      expect(new Set([...seen, ...result.current])).toEqual(new Set(["Checking"]));

      await pass(1);
      expect(engine.query.mock.calls).toEqual([["checkScheduledEventCard", "Wrath", "BestTarget", "OwnTurn"]]);
      expect(result.current).toEqual(["Ready"]);
    });

    it("asks again after a failed check, at the next change of the list", async () => {
      engine.query.mockRejectedValueOnce(new Error("engine lost"));
      const { result, rerender } = checksOf("Wrath of God");
      await pass(300);
      expect(result.current).toEqual(["Failed"]);

      rerender({ events: naming("Wrath of God", "Naturalize") });
      await pass(300);

      expect(result.current).toEqual(["Ready", "Ready"]);
    });
  });
});
