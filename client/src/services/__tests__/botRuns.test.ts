import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { FakeBotLab, UNREADABLE, runComparison, runHeader } from "../../test/helpers/fakeBotLab";
import type { GamePlan } from "../gamePlan";
import {
  NoAnswerError,
  askBotLab,
  compareRuns,
  deleteRun,
  fetchBotLab,
  listRuns,
  knowsPlans,
  loadPlanChoices,
  loadReplay,
  loadRun,
  startRun,
  stopRun,
  suggestPlan,
  type RunSettings,
} from "../botRuns";

const EMPTY_DECK = {
  main_deck: [], sideboard: [], commander: [], planar_deck: [], scheme_deck: [], attraction_deck: [],
  contraption_deck: [], sticker_sheets: [], signature_spell: [], companion: [], bracket_tier: null,
};
const SETTINGS: RunSettings = {
  deck_name: "Goblins",
  deck_list: { player: EMPTY_DECK, opponent: EMPTY_DECK, ai_decks: [], ai_difficulties: ["Passive"] },
  games: 500,
};
const RUN = runHeader();

/** One answer to whatever is asked, with a record of what that was. */
function answering(body: BodyInit | null, status = 200) {
  const fetch = vi.fn(async (_url: string, _init?: RequestInit) => new Response(body, { status }));
  vi.stubGlobal("fetch", fetch);
  return fetch;
}

let lab: FakeBotLab;

beforeEach(() => {
  lab = new FakeBotLab();
  vi.stubGlobal("fetch", lab.fetch);
});
afterEach(() => vi.unstubAllGlobals());

describe("fetchBotLab", () => {
  it("tells which program serves the app", async () => {
    expect(await fetchBotLab()).toEqual({ build: "ee2b9ef6-0123456789abcdef", threads: 7, turn_limit: 20, max_games: 5000, plans: 1, max_plan_rules: 100 });
  });

  // An older solo-lab and the development server answer every address without a file with the app's own page.
  it("is null when the app comes from somewhere else", async () => {
    answering("<!doctype html><title>phase.rs</title>");
    expect(await fetchBotLab()).toBeNull();
    answering(null, 404);
    expect(await fetchBotLab()).toBeNull();
    answering("{}");
    expect(await fetchBotLab()).toBeNull();
  });

  it("is null when nothing answers", async () => {
    lab.closed = true;
    expect(await fetchBotLab()).toBeNull();
  });
});

describe("askBotLab", () => {
  it("is null only for an answer that isn't the program's", async () => {
    expect((await askBotLab())?.threads).toBe(7);
    answering("<!doctype html>");
    expect(await askBotLab()).toBeNull();
    answering(null, 404);
    expect(await askBotLab()).toBeNull();
  });

  it("fails when nothing answers, or the program itself has a problem", async () => {
    lab.closed = true;
    await expect(askBotLab()).rejects.toMatchObject({ name: "NoAnswerError", kind: "closed" });
    answering(null, 500);
    await expect(askBotLab()).rejects.not.toBeInstanceOf(NoAnswerError);
  });
});

describe("a program that takes the question and doesn't answer", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    lab.silent = true;
  });
  afterEach(() => vi.useRealTimers());

  it.each([
    ["the runs", () => listRuns(), 15],
    ["a start, for which it may read all cards first", () => startRun(SETTINGS), 120],
  ])("is given up: %s", async (_, request, seconds) => {
    const outcome = vi.fn();
    void request().catch(outcome);
    await vi.advanceTimersByTimeAsync(seconds * 1000 - 100);
    expect(outcome).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(200);

    expect(outcome.mock.calls[0][0]).toMatchObject({ name: "NoAnswerError", kind: "silent" });
  });
});

describe("the runs", () => {
  it("are listed, and never from the browser's cache", async () => {
    const fetch = answering(JSON.stringify([RUN]));

    expect(await listRuns()).toEqual([RUN]);
    expect(fetch).toHaveBeenCalledExactlyOnceWith("/solo/bots/runs", expect.objectContaining({ cache: "no-store" }));
  });

  it("are loaded, stopped and deleted by their id", async () => {
    lab.runs = [{ ...RUN, state: "Running" }];

    expect((await loadRun(RUN.id))?.header.id).toBe(RUN.id);
    expect((await stopRun(RUN.id)).state).toBe("Stopped");
    await deleteRun(RUN.id);

    expect(lab.runs).toEqual([]);
    expect(lab.requests).toEqual([
      `GET /solo/bots/runs/${RUN.id}`,
      `POST /solo/bots/runs/${RUN.id}/stop`,
      `DELETE /solo/bots/runs/${RUN.id}`,
    ]);
  });

  it("are null when they are gone", async () => {
    expect(await loadRun(RUN.id)).toBeNull();
  });

  it("count as deleted when they are gone already", async () => {
    await expect(deleteRun(RUN.id)).resolves.toBeUndefined();
  });

  it("may be of a kind that this version can't read", async () => {
    lab.runs = [RUN, UNREADABLE];
    expect(await listRuns()).toEqual([RUN, UNREADABLE]);

    const refused = { name: "RunRefusedError", reason: "Unreadable" };
    await expect(loadRun(UNREADABLE.id)).rejects.toMatchObject(refused);
    await expect(stopRun(UNREADABLE.id)).rejects.toMatchObject(refused);
    await expect(loadReplay(UNREADABLE.id, 1)).rejects.toMatchObject(refused);
    await expect(compareRuns(RUN.id, UNREADABLE.id)).rejects.toMatchObject(refused);
    await deleteRun(UNREADABLE.id);
    expect(lab.runs).toEqual([RUN]);
  });

  it("aren't stopped when another copy of the program plays them", async () => {
    lab.runs = [{ ...RUN, state: "Running" }];
    lab.playedElsewhere = true;
    await expect(stopRun(RUN.id)).rejects.toMatchObject({ name: "RunRefusedError", reason: "StillRunning" });
  });

  it("say when nothing answers, also when the program stops in the middle of an answer", async () => {
    lab.closed = true;
    await expect(listRuns()).rejects.toBeInstanceOf(NoAnswerError);
    await expect(startRun(SETTINGS)).rejects.toBeInstanceOf(NoAnswerError);

    const cut = new Response("[");
    vi.spyOn(cut, "text").mockRejectedValue(new TypeError("network error"));
    vi.stubGlobal("fetch", async () => cut);
    await expect(listRuns()).rejects.toBeInstanceOf(NoAnswerError);
  });

  it("tell a wrong answer from none", async () => {
    answering(null, 500);
    await expect(listRuns()).rejects.not.toBeInstanceOf(NoAnswerError);
    answering("<!doctype html>");
    await expect(listRuns()).rejects.not.toBeInstanceOf(NoAnswerError);
  });
});

describe("startRun", () => {
  it("sends the settings and hands back the run", async () => {
    const outcome = await startRun(SETTINGS);

    expect(lab.starts).toEqual([SETTINGS]);
    expect(outcome).toEqual({ type: "Started", run: lab.runs[0] });
  });

  it.each([
    [400, { type: "UnknownCards", cards: ["Sol Rign"] }],
    [400, { type: "UnplayableEvents", cards: ["Forest"] }],
    [400, { type: "NotACommanderDeck", reason: "Commander deck must have exactly 100 cards (found 60)" }],
    [400, { type: "Games" }],
    [400, { type: "Opponents" }],
    [400, { type: "PlanRules" }],
    [409, { type: "AnotherRunIsGoingOn", id: RUN.id }],
    [503, { type: "NoCardData", reason: "card-data.json: not found" }],
  ])("says why the run can't start: %i %o", async (status, reason) => {
    lab.refusal = { status, body: reason };

    expect(await startRun(SETTINGS)).toEqual({ type: "Refused", reason });
  });

  it("fails on a refusal without a known reason", async () => {
    lab.refusal = { status: 400, body: { type: "Weather" } };
    await expect(startRun(SETTINGS)).rejects.toThrow("400");
    answering(null, 403);
    await expect(startRun(SETTINGS)).rejects.toThrow("403");
  });
});

describe("loadReplay", () => {
  it("hands over the replay as the text that the engine loads, and the log of each action", async () => {
    const entry = { seq: 0, turn: 1, phase: "Draw", category: "Turn", segments: [{ type: "Text", value: "Turn 1" }] };
    const fetch = answering(JSON.stringify({
      replay: { actions: [{ seq: 0 }] }, log: [[entry]], record: { number: 12 }, matches: "Same", turn_starts: [1],
    }));

    expect(await loadReplay(RUN.id, 12)).toEqual({
      type: "Replay", replay: '{"actions":[{"seq":0}]}', log: [[entry]], matches: "Same", turnStarts: [1],
    });
    expect(fetch.mock.calls[0][0]).toBe(`/solo/bots/runs/${RUN.id}/games/12/replay`);
  });

  it("says when there is no such game, or it wasn't finished", async () => {
    answering(JSON.stringify({ type: "NotFound" }), 404);
    expect(await loadReplay(RUN.id, 12)).toEqual({ type: "NoSuchGame" });
  });

  it("says when the run was made by another build", async () => {
    answering(JSON.stringify({ type: "OtherBuild" }), 409);
    expect(await loadReplay(RUN.id, 12)).toEqual({ type: "OtherBuild" });
  });
});

describe("a game that takes the program long to play again", () => {
  beforeEach(() => {
    lab.runs = [RUN];
  });

  it("is waited for, and played only once however often it is asked for", async () => {
    vi.useFakeTimers();
    const { answer } = lab.holdReplay();
    const [first, second] = [loadReplay(RUN.id, 1), loadReplay(RUN.id, 1)];
    await vi.advanceTimersByTimeAsync(3_600_000);
    vi.useRealTimers();
    const third = loadReplay(RUN.id, 1);
    expect(lab.requests).toEqual([`GET /solo/bots/runs/${RUN.id}/games/1/replay`]);
    answer();
    for (const game of [first, second, third]) expect(await game).toMatchObject({ type: "Replay" });

    await loadReplay(RUN.id, 1);
    expect(lab.requests).toHaveLength(2);
  });

  it("isn't taken for a closed window when the browser gives up on it", async () => {
    const { breakOff } = lab.holdReplay();
    const game = loadReplay(RUN.id, 1);
    breakOff();
    expect(await game).toEqual({ type: "TooLong" });

    lab.closed = true;
    await expect(loadReplay(RUN.id, 1)).rejects.toMatchObject({ name: "NoAnswerError", kind: "closed" });
  });
});

describe("compareRuns", () => {
  it("compares the second run with the first", async () => {
    const comparison = runComparison();
    const fetch = answering(JSON.stringify(comparison));

    expect(await compareRuns("1-1", "1-2")).toEqual(comparison);
    expect(fetch.mock.calls[0][0]).toBe("/solo/bots/compare?first=1-1&second=1-2");
  });

  it("is null for two runs that share no game", async () => {
    answering(null, 404);
    expect(await compareRuns("1-1", "1-2")).toBeNull();
  });
});

describe("a game plan for a deck", () => {
  const deck = SETTINGS.deck_list;

  it("is only for a program that knows plans", () => {
    expect(knowsPlans(lab.lab)).toBe(true);
    expect(knowsPlans({ ...lab.lab, plans: undefined })).toBe(false);
  });

  it("is suggested by the program", async () => {
    lab.suggestion = { rules: [{ type: "PlayEarly", card: "Krenko, Mob Boss" }] };
    expect(await suggestPlan(deck)).toEqual({ type: "Suggested", plan: lab.suggestion });
    expect(lab.asked).toEqual([deck]);
  });

  it("is refused for what a run is refused for", async () => {
    lab.planRefusal = { status: 400, body: { type: "UnknownCards", cards: ["Sol Rign"] } };
    expect(await suggestPlan(deck)).toEqual({ type: "Refused", reason: { type: "UnknownCards", cards: ["Sol Rign"] } });
    lab.planRefusal = { status: 500, body: { type: "Failed", reason: "a hole" } };
    await expect(suggestPlan(deck)).rejects.toThrow("500");
  });

  it("names what the program finds in the deck", async () => {
    lab.choices = { cards: ["Krenko, Mob Boss", "Mountain"], subtypes: ["Goblin"], missing: [["Shivan Dragon"]] };
    const plan: GamePlan = { rules: [{ type: "PlayEarly", card: "Shivan Dragon" }] };
    expect(await loadPlanChoices(deck, plan)).toEqual(lab.choices);
    expect([lab.asked, lab.askedPlans]).toEqual([[deck], [plan]]);
    lab.planRefusal = { status: 503, body: { type: "NoCardData", reason: "no file" } };
    await expect(loadPlanChoices(deck, plan)).rejects.toThrow("503");
  });

  // An address is kept in the browser's history, and a request's address in many a log.
  it("is never in an address", async () => {
    lab.suggestion = { rules: [{ type: "PlayEarly", card: "Krenko, Mob Boss" }] };
    await suggestPlan(deck);
    await loadPlanChoices(deck, lab.suggestion);
    await startRun({ ...SETTINGS, plan: lab.suggestion });
    expect(lab.requests).toEqual(["POST /solo/bots/plan", "POST /solo/bots/plan/choices", "POST /solo/bots/runs"]);
    expect(lab.starts[0].plan).toEqual(lab.suggestion);
  });
});
