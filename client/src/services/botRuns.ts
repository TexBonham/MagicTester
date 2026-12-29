/**
 * Runs of bot games, played and kept by `solo-lab`, the small program that also serves the app on the player's own
 * computer. Every number comes from there. The types mirror `crates/solo-bots/src/report.rs` and the answers of
 * `crates/solo-lab/src/bots/api.rs`.
 */
import type { GameLogEntry, LossReason, ScheduledEventRequest } from "../adapter/types";
import type { DeckListPayload } from "../providers/GameProvider";
import type { GamePlan } from "./gamePlan";

const BOTS_URL = "/solo/bots";

export const DEFAULT_GAMES = 500;

/** The program behind the app, as it describes itself. */
export interface BotLab {
  /** Which build of the program this is. */
  build: string;
  /** How many games it plays at once. */
  threads: number;
  /** A game that isn't won by this turn of the player's own counts as "no win". */
  turn_limit: number;
  /** The most games a run may have. */
  max_games: number;
  /** Which kind of game plan it knows; missing in a program from before there were any. */
  plans?: number;
  /** The most rules a game plan may have; missing in a program that doesn't say. */
  max_plan_rules?: number;
}

/** Whether the program can do something with a game plan. An older one would play without it and say nothing. */
export function knowsPlans({ plans = 0 }: BotLab): boolean {
  return plans >= 1;
}

/** What a run is started with. */
export interface RunSettings {
  deck_name: string;
  /** Exactly what a solo game with the same choices starts with. */
  deck_list: DeckListPayload;
  games: number;
  /** Missing for a run without one. */
  plan?: GamePlan;
}

export type RunState =
  /** Before the first game of the first run, which takes a while. */
  | "LoadingCards"
  | "Running"
  | "Done"
  /** Ended before its last game: by the player, or with the program. */
  | "Stopped";

export interface RunHeader {
  id: string;
  deck_name: string;
  opponents: number;
  events: ScheduledEventRequest[];
  /** How many rules the bot's game plan had, 0 without a plan; missing from a program that knows no plans. */
  plan_rules?: number;
  /** How many games were asked for. */
  games: number;
  finished: number;
  state: RunState;
  /** RFC 3339. */
  started: string;
  seconds: number;
  /** Null when the run is over, and until the program can tell. */
  seconds_left: number | null;
  build: string;
  /** The `turn_limit` that the run was played with. */
  turn_limit: number;
  /** The finished games that neither crashed nor stalled, on which the results rest. */
  counted: number;
  /** The turn of the median win; null when that is a game without a win, or no game counts. */
  typical_win: number | null;
}

/** A run on the disk that this version of the program can't read. It can only be deleted. */
export interface UnreadableRun {
  id: string;
  /** RFC 3339. */
  started: string;
  state: "Unreadable";
}

/** A line of the program's list. */
export type ListedRun = RunHeader | UnreadableRun;

export function isUnreadable(run: ListedRun): run is UnreadableRun {
  return run.state === "Unreadable";
}

/** Why a run can't start. */
export type SettingsProblem =
  | { type: "UnknownCards"; cards: string[] }
  | { type: "UnplayableEvents"; cards: string[] }
  | { type: "NotACommanderDeck"; reason: string }
  | { type: "Games" }
  | { type: "Opponents" }
  /** The game plan has too many. */
  | { type: "PlanRules" };

export type RunRefusal =
  | SettingsProblem
  | { type: "AnotherRunIsGoingOn"; id: string }
  /** The program has no cards to play with; `reason` is its own note about the file. */
  | { type: "NoCardData"; reason: string };

export type StartOutcome =
  | { type: "Started"; run: RunHeader }
  | { type: "Refused"; reason: RunRefusal };

/** How a game ended for the tested deck; `turn` counts its own turns. */
export type Ending =
  | { type: "Won"; turn: number; reasons: LossReason[]; card: string | null }
  | { type: "LostToOwnCards"; turn: number; reasons: LossReason[]; card: string | null }
  | { type: "TurnLimit" }
  | { type: "Stalled"; reason: string }
  | { type: "Crashed"; message: string };

export interface RunGame {
  number: number;
  ending: Ending;
}

/** A mean with its 95 % margin, which a single game doesn't have. */
export interface Estimate {
  value: number;
  margin: number | null;
}

export interface WayToWin {
  reason: LossReason;
  card: string | null;
  games: number;
}

export interface CardDamage {
  card: string;
  total: number;
}

export type StuckReason =
  | "TooExpensive" | "ManaWentElsewhere" | "NothingToAnswer" | "NotPlayable" | "HeldByBot"
  /** The bot could have played it, but a rule of its game plan kept it in hand. */
  | "SavedByPlan";

export type CardKind = "Land" | "Spell";

/** Counts copies, not games. */
export interface CardSummary {
  card: string;
  kind: CardKind;
  seen: number;
  played: number;
  stuck: Partial<Record<StuckReason, number>>;
  average_turn_played: number | null;
}

export interface TurnSummary {
  games: number;
  no_land_played: number;
  /** Of those, the games without a land in hand. */
  no_land_in_hand: number;
  mana_unused: number;
}

/** The results of a run, or of the part of it that is finished. */
export interface RunSummary {
  games: number;
  won: number;
  no_win: number;
  lost_to_own_cards: number;
  /** The numbers of the games that stalled, and of those that crashed. */
  stalled: number[];
  crashed: number[];
  typical_win: number | null;
  earliest_win: number | null;
  average_win: Estimate | null;
  /** Games won by each own turn: the first is turn 1. */
  won_by_turn: number[];
  ways: WayToWin[];
  damage: CardDamage[];
  cards: CardSummary[];
  /** Per own turn: the first is turn 1. */
  turns: TurnSummary[];
}

export interface RunResults {
  header: RunHeader;
  summary: RunSummary;
  games: RunGame[];
}

/** What the second of two runs has otherwise than the first. */
export interface RunChange {
  /** The cards that only the second deck has, and those that only the first one has; a card once for each copy. */
  cards_in: string[];
  cards_out: string[];
  /** The cards above are those of the whole deck, so a commander that changes places with one of them is in neither list. */
  commanders: "Same" | "Different";
  /** `Added`: the second run has the events of the first and more; `Removed`: the other way round. */
  events: "Same" | "Added" | "Removed" | "Other";
  opponents: "Same" | "Different";
  /** Missing from a program that knows no plans. */
  plan?: "Same" | "Different";
}

/** Whether a difference is more than chance. */
export type Clarity = "Clear" | "NotClear";

/** Two runs, by the games they share: the second minus the first. */
export interface RunComparison {
  games: number;
  /** A game without a win counts as won in the turn after the limit. */
  turns: Estimate;
  turns_difference: Clarity;
  /** Percent of the games won within the limit. */
  won: Estimate;
  won_difference: Clarity;
  change: RunChange;
}

/** Whether the same version of the program played both runs. In another one the bot may play the same game otherwise. */
export function sameProgram(first: RunHeader, second: RunHeader): boolean {
  return first.build === second.build;
}

const sameDecksAndProgram = (change: RunChange, first: RunHeader, second: RunHeader) =>
  sameProgram(first, second) && change.opponents === "Same" && change.commanders === "Same"
  && change.cards_in.length === 0 && change.cards_out.length === 0;

/** Whether the runs differ only in their events, so that the difference in turns comes from these. */
export function onlyEventsChanged(
  { change }: RunComparison, events: RunChange["events"], first: RunHeader, second: RunHeader,
): boolean {
  return change.events === events && change.plan !== "Different" && sameDecksAndProgram(change, first, second);
}

/** Whether nothing but a game plan tells the runs apart, which `planned` was played with and `other` without. */
export function onlyPlanAdded({ change }: RunComparison, other: RunHeader, planned: RunHeader): boolean {
  return change.plan === "Different" && change.events === "Same" && sameDecksAndProgram(change, other, planned)
    && !other.plan_rules && Boolean(planned.plan_rules);
}

/** A game to watch. */
export interface RecordedGame {
  /** The recording as text, the form in which the engine loads it. */
  replay: string;
  /** What each of its actions wrote into the game's log. */
  log: GameLogEntry[][];
  /** The step at which each turn of the game begins. */
  turnStarts: number[];
  /** Whether the game has ended as it did in the run. */
  matches: "Same" | "Different";
}

export type ReplayAnswer =
  | ({ type: "Replay" } & RecordedGame)
  /** The run has no game with this number, or none that was finished. */
  | { type: "NoSuchGame" }
  /** The run was made by another build of the program, which may play the game differently. */
  | { type: "OtherBuild" }
  /** The browser has stopped waiting, and the program is still playing the game. */
  | { type: "TooLong" };

/** The program that serves the app says nothing. */
export class NoAnswerError extends Error {
  constructor(
    /** `closed`: nobody is there, so its window was closed. `silent`: it took the question and never answered. */
    readonly kind: "closed" | "silent",
    cause: unknown,
  ) {
    super("solo-lab doesn't answer", { cause });
    this.name = "NoAnswerError";
  }
}

const RUN_PROBLEMS = ["Unreadable", "StillRunning"] as const;
/** `StillRunning`: another copy of the program plays the run, so this one leaves it alone. */
export type RunProblem = (typeof RUN_PROBLEMS)[number];

/** The program won't do that with this run. */
export class RunRefusedError extends Error {
  constructor(readonly reason: RunProblem) {
    super(`solo-lab refuses: ${reason}`);
    this.name = "RunRefusedError";
  }
}

/** How long an answer may take: what the program has at hand, and what it may have to read the cards for, as a start. */
const AT_HAND_MS = 15_000;
const START_MS = 120_000;

interface Answer {
  response: Response;
  text: string;
}

/** The error for an answer that isn't what was asked for. */
function failure(answer: Answer): Error {
  const problem = readRefusal<{ type: RunProblem }>(answer, RUN_PROBLEMS);
  const { status, url } = answer.response;
  return problem ? new RunRefusedError(problem.type) : new Error(`solo-lab answered ${status} to ${url}`);
}

interface Question {
  method?: "GET" | "POST" | "DELETE";
  body?: unknown;
  /** Null: as long as the browser waits. */
  limitMs?: number | null;
}

async function ask(path: string, { method = "GET", body, limitMs = AT_HAND_MS }: Question = {}): Promise<Answer> {
  const patience = new AbortController();
  const timer = limitMs === null ? undefined : setTimeout(() => patience.abort(), limitMs);
  try {
    const response = await fetch(`${BOTS_URL}${path}`, {
      method,
      cache: "no-store",
      signal: patience.signal,
      // The program refuses a change without this header, which another website can't send.
      ...(method !== "GET" && { headers: { "Content-Type": "application/json" } }),
      ...(body !== undefined && { body: JSON.stringify(body) }),
    });
    return { response, text: await response.text() };
  } catch (error) {
    throw new NoAnswerError(patience.signal.aborted ? "silent" : "closed", error);
  } finally {
    clearTimeout(timer);
  }
}

function read<T>(answer: Answer): T {
  if (!answer.response.ok) throw failure(answer);
  return JSON.parse(answer.text) as T;
}

/** The body of a refusal, when it is one that the API names; undefined for any other. */
function readRefusal<T extends { type: string }>({ text }: Answer, types: readonly T["type"][]): T | undefined {
  try {
    const body = JSON.parse(text) as T | null;
    return body && types.includes(body.type) ? body : undefined;
  } catch {
    return undefined;
  }
}

const runPath = (id: string) => `/runs/${encodeURIComponent(id)}`;

/** The program that plays the bot games; null when something else serves the app and answers in its place. */
export async function askBotLab(): Promise<BotLab | null> {
  const answer = await ask("");
  if (answer.response.status === 404) return null;
  if (!answer.response.ok) throw failure(answer);
  try {
    const lab = JSON.parse(answer.text) as Partial<BotLab> | null;
    return typeof lab?.build === "string" ? (lab as BotLab) : null;
  } catch {
    // The app's own page, which its other servers send for every address.
    return null;
  }
}

/** Whether bot games can be played here: the program, or null for whatever reason there is none. */
export async function fetchBotLab(): Promise<BotLab | null> {
  return askBotLab().catch(() => null);
}

/** Whether the run hasn't come to its end. */
export function isGoing(run: ListedRun): run is RunHeader & { state: "LoadingCards" | "Running" } {
  const { state } = run;
  return state === "LoadingCards" || state === "Running";
}

/** Newest first. */
export async function listRuns(): Promise<ListedRun[]> {
  return read(await ask("/runs"));
}

const REFUSALS = [
  "UnknownCards", "UnplayableEvents", "NotACommanderDeck", "Games", "Opponents", "PlanRules", "AnotherRunIsGoingOn",
  "NoCardData",
] as const satisfies readonly RunRefusal["type"][];

export async function startRun(settings: RunSettings): Promise<StartOutcome> {
  const answer = await ask("/runs", { method: "POST", body: settings, limitMs: START_MS });
  if (answer.response.ok) return { type: "Started", run: read(answer) };
  const reason = readRefusal<RunRefusal>(answer, REFUSALS);
  if (!reason) throw failure(answer);
  return { type: "Refused", reason };
}

/** What the rules of a plan for a deck can name, as the program finds it in the deck, and what they name in vain. */
export interface PlanChoices {
  /** Each card once, by the name that a rule has to use. */
  cards: string[];
  subtypes: string[];
  /** For each rule that was asked about, in their order, what it names and the deck hasn't. The bot skips that. */
  missing: string[][];
}

export type PlanSuggestion =
  | { type: "Suggested"; plan: GamePlan }
  /** No run could start with the deck either. */
  | { type: "Refused"; reason: RunRefusal };

/** Has the program write a first draft of a plan for the player's deck in the list. */
export async function suggestPlan(deckList: DeckListPayload): Promise<PlanSuggestion> {
  const answer = await ask("/plan", { method: "POST", body: deckList, limitMs: START_MS });
  if (answer.response.ok) return { type: "Suggested", plan: read(answer) };
  const reason = readRefusal<RunRefusal>(answer, REFUSALS);
  if (!reason) throw failure(answer);
  return { type: "Refused", reason };
}

export async function loadPlanChoices(deckList: DeckListPayload, plan: GamePlan): Promise<PlanChoices> {
  return read(await ask("/plan/choices", { method: "POST", body: { deck_list: deckList, plan }, limitMs: START_MS }));
}

/** Whether the program plays the run without the game plan that it was given, because it doesn't know any. */
export function isPlanLeftOut({ plan }: RunSettings, run: RunHeader): boolean {
  return Boolean(plan?.rules.length) && !run.plan_rules;
}

/** The run with its results so far, also while it goes on; null when there is no such run. */
export async function loadRun(id: string): Promise<RunResults | null> {
  const answer = await ask(runPath(id));
  return answer.response.status === 404 ? null : read(answer);
}

/** Ends the run; the games that have finished stay. */
export async function stopRun(id: string): Promise<RunHeader> {
  return read(await ask(`${runPath(id)}/stop`, { method: "POST" }));
}

export async function deleteRun(id: string): Promise<void> {
  const answer = await ask(runPath(id), { method: "DELETE" });
  // 404: it is gone already, from another tab.
  if (!answer.response.ok && answer.response.status !== 404) throw failure(answer);
}

/** The games that the program is playing again for this page. */
const replaying = new Map<string, Promise<ReplayAnswer>>();

/**
 * Has the program play game `number` of the run again. That can take long, and nothing stops the program once it has
 * begun, so whoever asks for the same game meanwhile gets the same answer.
 */
export function loadReplay(id: string, number: number): Promise<ReplayAnswer> {
  const path = `${runPath(id)}/games/${number}/replay`;
  const begun = replaying.get(path);
  if (begun) return begun;
  const replay = askForReplay(path).finally(() => replaying.delete(path));
  replaying.set(path, replay);
  return replay;
}

async function askForReplay(path: string): Promise<ReplayAnswer> {
  let answer: Answer;
  try {
    answer = await ask(path, { limitMs: null });
  } catch (error) {
    // Some browsers break off a question after five minutes. That looks like a closed window, but there the program is gone.
    if (await fetchBotLab()) return { type: "TooLong" };
    throw error;
  }
  if (answer.response.ok) {
    // `record`, how the game went this time, comes too, but nothing here shows it.
    const { replay, log, turn_starts, matches } = read<{
      replay: unknown; log: GameLogEntry[][]; turn_starts: number[]; matches: RecordedGame["matches"];
    }>(answer);
    return { type: "Replay", replay: JSON.stringify(replay), log, turnStarts: turn_starts, matches };
  }
  if (answer.response.status === 404) return { type: "NoSuchGame" };
  const refusal = readRefusal<Extract<ReplayAnswer, { type: "OtherBuild" }>>(answer, ["OtherBuild"]);
  if (!refusal) throw failure(answer);
  return refusal;
}

/** What the second run costs against the first; null when they share no game. */
export async function compareRuns(first: string, second: string): Promise<RunComparison | null> {
  const answer = await ask(`/compare?${new URLSearchParams({ first, second })}`);
  return answer.response.status === 404 ? null : read(answer);
}
