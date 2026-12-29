import {
  isGoing, isUnreadable, type BotLab, type ListedRun, type PlanChoices, type UnreadableRun, type RunChange, type RunComparison, type RunGame, type RunHeader, type RunResults, type RunSettings, type RunSummary,
} from "../../services/botRuns";
import type { GamePlan } from "../../services/gamePlan";

/** A run as `solo-lab` lists it: finished, unless `changes` say otherwise. */
export function runHeader(changes: Partial<RunHeader> = {}): RunHeader {
  return {
    id: "20261225-101500-01",
    deck_name: "Goblins",
    opponents: 1,
    events: [],
    games: 500,
    finished: 500,
    state: "Done",
    started: "2026-12-25T10:15:00Z",
    seconds: 360,
    seconds_left: null,
    build: "ee2b9ef6-0123456789abcdef",
    typical_win: 7,
    turn_limit: 20,
    counted: changes.finished ?? 500,
    ...changes,
  };
}

/** A run on the disk that this version of the program can't read: another format, or a damaged file. */
export const UNREADABLE: UnreadableRun = { id: "20261220-213045-01", started: "2026-12-20T21:30:45Z", state: "Unreadable" };

/** The results of 100 made-up games: 97 won by turn 20, one without a win and two lost to the deck's own cards. */
export const SUMMARY: RunSummary = {
  games: 100,
  won: 97,
  no_win: 1,
  lost_to_own_cards: 2,
  stalled: [],
  crashed: [],
  typical_win: 11,
  earliest_win: 6,
  average_win: { value: 11.62, margin: 0.49 },
  won_by_turn: [0, 0, 0, 0, 0, 2, 9, 20, 34, 47, 58, 66, 74, 80, 85, 89, 92, 94, 96, 97],
  ways: [
    { reason: "LifeTotal", card: null, games: 80 },
    { reason: "EffectStatedLoss", card: "Door to Nothingness", games: 14 },
    { reason: "LifeTotal", card: "Goblin Grenade", games: 3 },
  ],
  damage: [
    { card: "Krenko, Mob Boss", total: 1902 },
    { card: "Goblin Guide", total: 840 },
    { card: "Siege-Gang Commander", total: 610 },
    { card: "Mogg Fanatic", total: 44 },
  ],
  cards: [
    { card: "Counterspell", kind: "Spell", seen: 18, played: 0, stuck: { NothingToAnswer: 17, NotPlayable: 1 }, average_turn_played: null },
    { card: "Goblin Guide", kind: "Spell", seen: 40, played: 38, stuck: { HeldByBot: 2 }, average_turn_played: 3.25 },
    { card: "Krenko, Mob Boss", kind: "Spell", seen: 100, played: 100, stuck: {}, average_turn_played: 4.5 },
    { card: "Mountain", kind: "Land", seen: 100, played: 100, stuck: { HeldByBot: 12, NotPlayable: 3 }, average_turn_played: 1.2 },
    { card: "Shatterstorm", kind: "Spell", seen: 14, played: 3, stuck: { HeldByBot: 7, ManaWentElsewhere: 2, TooExpensive: 1 }, average_turn_played: 9 },
    { card: "Siege-Gang Commander", kind: "Spell", seen: 30, played: 21, stuck: { ManaWentElsewhere: 3, TooExpensive: 6 }, average_turn_played: 7.1 },
  ],
  turns: Array.from({ length: 20 }, (_, i) => ({
    games: 100 - 4 * i,
    no_land_played: 2 + 5 * i,
    no_land_in_hand: 1 + 4 * i,
    mana_unused: 0.3 * (i + 1),
  })),
};

/** Two runs of the same deck, the second with further events: 100 shared games, and a clear difference. */
export function runComparison({ change, ...changes }: Partial<Omit<RunComparison, "change">> & { change?: Partial<RunChange> } = {}): RunComparison {
  return {
    games: 100,
    turns: { value: 1.71, margin: 0.66 },
    won: { value: -2, margin: 3 },
    turns_difference: "Clear",
    won_difference: "NotClear",
    change: { cards_in: [], cards_out: [], commanders: "Same", events: "Added", opponents: "Same", ...change },
    ...changes,
  };
}

/** Games 1 to `count`: most are won, and every tenth ends in another way. */
export function runGames(count: number): RunGame[] {
  return Array.from({ length: count }, (_, i) => {
    const number = i + 1;
    if (number % 40 === 0) return { number, ending: { type: "Crashed", message: "index out of bounds" } };
    if (number % 30 === 0) return { number, ending: { type: "Stalled", reason: "no legal action" } };
    if (number % 20 === 0) return { number, ending: { type: "TurnLimit" } };
    if (number % 10 === 0) return { number, ending: { type: "LostToOwnCards", turn: 9, reasons: ["LifeTotal"], card: null } };
    if (number % 7 === 0) return { number, ending: { type: "Won", turn: 9, reasons: ["EffectStatedLoss"], card: "Door to Nothingness" } };
    return { number, ending: { type: "Won", turn: 11, reasons: ["LifeTotal"], card: null } };
  });
}

export function runResults(header: RunHeader, summary: RunSummary = SUMMARY, games: RunGame[] = []): RunResults {
  return { header, summary, games };
}

const NOT_FOUND = () => json({ type: "NotFound" }, 404);
const CANT_READ = () => json({ type: "Unreadable" }, 409);

const json = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), { status, headers: { "Content-Type": "application/json" } });

/**
 * `solo-lab`'s bot games behind a fake `fetch`, with the requests and answers of its API. It plays no game: a test
 * changes `runs` and lets the app ask again. `closed` is the black window closed, so that nothing answers.
 */
export class FakeBotLab {
  lab: BotLab = { build: "ee2b9ef6-0123456789abcdef", threads: 7, turn_limit: 20, max_games: 5000, plans: 1, max_plan_rules: 100 };
  runs: ListedRun[] = [];
  /** Another copy of the program plays the run that goes on. */
  playedElsewhere = false;
  closed = false;
  /** It takes the question and never answers. */
  silent = false;
  /** What the runs have to show; `SUMMARY` without any games for a run that isn't here. */
  readonly results = new Map<string, Pick<RunResults, "summary" | "games">>();
  /** By "first second": what the second run costs against the first. Two that aren't here share no game. */
  readonly comparisons = new Map<string, RunComparison>();
  /** What the program answers when it is asked for a game to watch. */
  replay: { status: number; body: unknown } = { status: 200, body: { replay: {}, log: [], turn_starts: [], matches: "Same" } };
  private playing: Promise<void> | null = null;
  /** The first start has to wait for the cards: the run is listed, and its start isn't answered until `cardsRead`. */
  private cards: { read: Promise<void>; done: () => void } | null = null;
  /** Answers the next start in place of a new run. */
  refusal: { status: number; body: unknown } | null = null;
  /** What the program suggests for every deck, and finds in it. */
  suggestion: GamePlan = { rules: [] };
  choices: PlanChoices = { cards: ["Krenko, Mob Boss", "Mountain"], subtypes: ["Goblin", "Warrior"], missing: [] };
  /** Answers every question about a plan in place of these. */
  planRefusal: { status: number; body: unknown } | null = null;
  /** The suggestion waits for this, as the real one does while all cards are read. */
  thinking: Promise<void> | null = null;
  /** The deck list of every question about a plan, and the plans that it was asked about. */
  readonly asked: RunSettings["deck_list"][] = [];
  readonly askedPlans: GamePlan[] = [];
  /** Every request as "GET /solo/bots/runs". */
  readonly requests: string[] = [];
  /** The settings of every start that was asked for. */
  readonly starts: RunSettings[] = [];

  /** The program is at the replay from now on, until it answers or the browser has waited long enough. */
  holdReplay(): { answer: () => void; breakOff: () => void } {
    let [answer, breakOff] = [() => {}, () => {}];
    this.playing = new Promise((resolve, reject) => {
      answer = resolve;
      breakOff = () => reject(new TypeError("Failed to fetch"));
    });
    return { answer, breakOff };
  }

  holdCards(): void {
    let done = () => {};
    const read = new Promise<void>((resolve) => { done = resolve; });
    this.cards = { read, done };
  }

  cardsRead(): void {
    this.cards?.done();
    this.cards = null;
  }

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
      return new Response("Forbidden", { status: 403 });
    }
    return this.answer(method, path.replace("/solo/bots", ""), init);
  };

  private async answer(method: string, path: string, init: RequestInit): Promise<Response> {
    if (path === "") return json(this.lab);
    if (path === "/runs") return method === "POST" ? this.start(String(init.body)) : json(this.runs);
    if (path === "/plan" || path === "/plan/choices") {
      const body: unknown = JSON.parse(String(init.body));
      if (path === "/plan") this.asked.push(body as RunSettings["deck_list"]);
      else {
        const { deck_list, plan } = body as Pick<RunSettings, "deck_list"> & { plan: GamePlan };
        this.asked.push(deck_list);
        this.askedPlans.push(plan);
      }
      if (path === "/plan") await this.thinking;
      if (this.planRefusal) return json(this.planRefusal.body, this.planRefusal.status);
      return json(path === "/plan" ? this.suggestion : this.choices);
    }
    if (path.startsWith("/compare?")) {
      const asked = new URLSearchParams(path.slice(path.indexOf("?")));
      if (this.runs.some((run) => isUnreadable(run) && [...asked.values()].includes(run.id))) return CANT_READ();
      const comparison = this.comparisons.get(`${asked.get("first")} ${asked.get("second")}`);
      return comparison ? json(comparison) : NOT_FOUND();
    }
    const [, id, action] = /^\/runs\/([0-9-]+)(\/stop|\/games\/\d+\/replay)?$/.exec(path) ?? [];
    const run = this.runs.find((known) => known.id === id);
    if (!run) return NOT_FOUND();
    if (method === "DELETE") {
      if (isGoing(run)) return json({ type: "StillRunning" }, 409);
      this.runs = this.runs.filter((known) => known !== run);
      return new Response(null, { status: 204 });
    }
    if (isUnreadable(run)) return CANT_READ();
    if (action?.endsWith("/replay")) {
      await this.playing;
      return json(this.replay.body, this.replay.status);
    }
    if (action) {
      if (this.playedElsewhere) return json({ type: "StillRunning" }, 409);
      if (isGoing(run)) this.change(run.id, { state: "Stopped", seconds_left: null });
      return json(this.runs.find((known) => known.id === id));
    }
    const { summary, games } = this.results.get(run.id) ?? {};
    return json(runResults(run, summary, games));
  }

  private async start(body: string): Promise<Response> {
    const settings = JSON.parse(body) as RunSettings;
    this.starts.push(settings);
    const going = this.runs.find(isGoing);
    if (going) return json({ type: "AnotherRunIsGoingOn", id: going.id }, 409);
    const { id } = this.add(settings);
    await this.cards?.read;
    if (this.refusal) {
      const { status, body: reason } = this.refusal;
      this.refusal = null;
      this.runs = this.runs.filter((run) => run.id !== id);
      return json(reason, status);
    }
    // Unless it was stopped in the meantime.
    if (this.runs.some((run) => run.id === id && isGoing(run))) this.change(id, { state: "Running" });
    return json(this.runs.find((run) => run.id === id), 201);
  }

  private add(settings: RunSettings): RunHeader {
    const run = runHeader({
      id: `20261225-120000-${String(this.runs.length + 1).padStart(2, "0")}`,
      deck_name: settings.deck_name,
      opponents: 1 + settings.deck_list.ai_decks.length,
      events: settings.deck_list.scheduled_events ?? [],
      // One from before there were plans plays without them and says nothing.
      ...(this.lab.plans && { plan_rules: settings.plan?.rules.length ?? 0 }),
      games: settings.games,
      finished: 0,
      state: "LoadingCards",
      started: "2026-12-25T12:00:00Z",
      seconds: 0,
      typical_win: null,
    });
    this.runs = [run, ...this.runs];
    return run;
  }

  /** What the program has done since it was last asked. */
  change(id: string, changes: Partial<RunHeader>): void {
    const counted = changes.finished === undefined ? {} : { counted: changes.finished };
    this.runs = this.runs.map((run) => (run.id === id && !isUnreadable(run) ? { ...run, ...counted, ...changes } : run));
  }
}
