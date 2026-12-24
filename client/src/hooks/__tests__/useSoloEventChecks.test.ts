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
    expect(engine.query).toHaveBeenCalledWith("checkScheduledEventCard", "Wrath of God");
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
});
