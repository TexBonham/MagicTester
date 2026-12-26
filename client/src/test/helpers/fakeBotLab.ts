import type { BotLab, RunHeader, RunResults, RunSettings } from "../../services/botRuns";

/** A run as `solo-lab` lists it: finished, unless `changes` say otherwise. */
export function runHeader(changes: Partial<RunHeader> = {}): RunHeader {
  return {
    id: "20261225-101500-1",
    deck_name: "Goblins",
    opponents: 1,
    events: [],
    games: 500,
    finished: 500,
    state: "Done",
    started: "2026-12-25T10:15:00Z",
    seconds: 360,
    seconds_left: null,
    build: "0.149.0+abc1234",
    typical_win: 7,
    turn_limit: 20,
    counted: changes.finished ?? 500,
    ...changes,
  };
}

/** What a run that has only just started reports. */
export function runResults(header: RunHeader): RunResults {
  return {
    header,
    summary: {
      games: 0, won: 0, no_win: 0, lost_to_own_cards: 0, stalled: [], crashed: [],
      typical_win: null, earliest_win: null, average_win: null,
      won_by_turn: [], ways: [], damage: [], cards: [], turns: [],
    },
    games: [],
  };
}

const json = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), { status, headers: { "Content-Type": "application/json" } });

/**
 * `solo-lab`'s bot games behind a fake `fetch`, with the requests and answers of its API. It plays no game: a test
 * changes `runs` and lets the app ask again. `closed` is the black window closed, so that nothing answers.
 */
export class FakeBotLab {
  lab: BotLab = { build: "0.149.0+abc1234", threads: 7, turn_limit: 20, max_games: 5000 };
  runs: RunHeader[] = [];
  closed = false;
  /** It takes the question and never answers. */
  silent = false;
  /** Answers the next start in place of a new run. */
  refusal: { status: number; body: unknown } | null = null;
  /** Every request as "GET /solo/bots/runs". */
  readonly requests: string[] = [];
  /** The settings of every start that was asked for. */
  readonly starts: RunSettings[] = [];

  readonly fetch = async (input: RequestInfo | URL, init: RequestInit = {}): Promise<Response> => {
    const path = String(input);
    const method = init.method ?? "GET";
    if (!path.startsWith("/solo/")) return new Response(null, { status: 404 });
    this.requests.push(`${method} ${path}`);
    if (this.closed) throw new TypeError("Failed to fetch");
    if (this.silent) {
      return new Promise((_, reject) =>
        init.signal?.addEventListener("abort", () => reject(new DOMException("Aborted", "AbortError"))));
    }
    // As the real one: without this, another website could start games.
    if (method !== "GET" && new Headers(init.headers).get("Content-Type") !== "application/json") {
      return new Response(null, { status: 403 });
    }
    return this.answer(method, path.replace("/solo/bots", ""), init);
  };

  private answer(method: string, path: string, init: RequestInit): Response {
    if (path === "") return json(this.lab);
    if (path === "/runs") return method === "POST" ? this.start(String(init.body)) : json(this.runs);
    const [, id, action] = /^\/runs\/([0-9-]+)(\/stop)?$/.exec(path) ?? [];
    const run = this.runs.find((known) => known.id === id);
    if (!run) return new Response(null, { status: 404 });
    if (method === "DELETE") {
      if (run.state === "Running") return new Response(null, { status: 409 });
      this.runs = this.runs.filter((known) => known !== run);
      return new Response(null, { status: 204 });
    }
    if (action) {
      this.change(run.id, { state: "Stopped", seconds_left: null });
      return json(this.runs.find((known) => known.id === id));
    }
    return json(runResults(run));
  }

  private start(body: string): Response {
    const settings = JSON.parse(body) as RunSettings;
    this.starts.push(settings);
    if (this.refusal) {
      const { status, body: reason } = this.refusal;
      this.refusal = null;
      return json(reason, status);
    }
    const going = this.runs.find((run) => run.state === "Running" || run.state === "LoadingCards");
    if (going) return json({ type: "AnotherRunIsGoingOn", id: going.id }, 409);
    const run = runHeader({
      id: `20261225-120000-${this.runs.length + 1}`,
      deck_name: settings.deck_name,
      opponents: 1 + settings.deck_list.ai_decks.length,
      events: settings.deck_list.scheduled_events ?? [],
      games: settings.games,
      finished: 0,
      state: "Running",
      started: "2026-12-25T12:00:00Z",
      seconds: 0,
      typical_win: null,
    });
    this.runs = [run, ...this.runs];
    return json(run, 201);
  }

  /** What the program has done since it was last asked. */
  change(id: string, changes: Partial<RunHeader>): void {
    const counted = changes.finished === undefined ? {} : { counted: changes.finished };
    this.runs = this.runs.map((run) => (run.id === id ? { ...run, ...counted, ...changes } : run));
  }
}
