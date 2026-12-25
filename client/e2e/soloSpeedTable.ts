// Where the time of an action went, and the tables of it: `node e2e/soloSpeedTable.ts <folder>` prints them from the
// results that soloSpeed.spec.ts wrote there, for the run's summary and as annotations. For a text file it prints that.
import { appendFileSync, readdirSync, readFileSync } from "node:fs";
import { basename, join } from "node:path";
import { fileURLToPath } from "node:url";
import type { Call, Span } from "./soloSpeedProbe";

export const SHARES = [
  "script", "drawing", "apply", "choose", "seats", "board", "legal", "copies", "parse", "handover", "queue", "idle",
] as const;
export type Share = (typeof SHARES)[number];

const MEANING: Record<Share, string> = {
  script: "Page: the app's own code, React for the most part, in frames of 50 ms or longer",
  drawing: "Page: the browser's part of those frames: styles, layout, painting",
  apply: "Engine: carrying out the action",
  choose: "Engine: choosing what an opponent does",
  seats: "Engine: the opponents' steps and the player's recommended passes, many in one call",
  board: "Engine: working out the board to show and writing it as JSON",
  legal: "Engine: listing the player's legal actions with their costs, and writing them as JSON",
  copies: "Engine: writing the whole game as JSON, for undo and for the save",
  parse: "Engine's worker: turning those JSON texts into JavaScript objects",
  handover: "Copying the objects from the worker to the page",
  queue: "Waiting for the worker, which was still copying the game for the step before",
  idle: "Nothing of the above: animations, timers, and frames shorter than 50 ms",
};

/** One measured action. */
export interface Measured {
  action: string;
  /** The app's animation speed: 1 is the default, 0 is off. */
  speed: number;
  /** The board that was on screen. */
  view: "classic" | "table";
  /** Not counted: the first of its kind. */
  warmUp: boolean;
  permanents: number;
  total: number;
  /** From the click until the page had the engine's first answer. */
  firstAnswer: number;
  /** For how long the engine's worker went on after the result was shown. */
  tail: number;
  /** Actions that the engine carried out. */
  steps: number;
  /** Characters of JSON for one reading of the board. */
  boardSize: number;
  shares: Record<Share, number>;
}
export interface Results {
  app: string;
  machine: string;
  /** Milliseconds to load what a game needs, by the kind of request. */
  setup: Record<string, number>;
  measured: Measured[];
}

type Stretch = [from: number, to: number];
const length = (stretches: Stretch[]) => stretches.reduce((sum, [from, to]) => sum + to - from, 0);

/** What lies between `from` and `to` of these stretches, in order and without overlaps. */
function within(stretches: Stretch[], from: number, to: number): Stretch[] {
  const result: Stretch[] = [];
  for (const [start, end] of stretches.map(([a, b]): Stretch => [Math.max(a, from), Math.min(b, to)]).sort((a, b) => a[0] - b[0])) {
    const last = result.at(-1);
    if (end <= start) continue;
    if (last && start <= last[1]) last[1] = Math.max(last[1], end);
    else result.push([start, end]);
  }
  return result;
}

/** `stretches` without `taken`, both in order and without overlaps. */
function without(stretches: Stretch[], taken: Stretch[]): Stretch[] {
  return stretches.flatMap(([from, to]) => {
    const free: Stretch[] = [];
    let at = from;
    for (const [start, end] of taken) {
      if (end <= at || start >= to) continue;
      if (start > at) free.push([at, start]);
      at = Math.max(at, end);
    }
    if (at < to) free.push([at, to]);
    return free;
  });
}

const PART: Record<string, Share> = {
  submit_action: "apply", submit_interaction_js: "apply", submit_ai_action_proposal: "apply",
  get_ai_action_proposal: "choose", play_passive_seats: "seats", get_game_state: "board", get_legal_actions_for_viewer_js: "legal",
  capture_local_checkpoint: "copies",
};

/**
 * Give each moment of the action to one thing, so that the shares add up to the total. Where the page and the engine
 * worked at the same time it is the page's: it takes the engine's answer only when it is free again.
 */
export function shares({ from, to, calls, frames, tasks }: Span): Record<Share, number> {
  const result = Object.fromEntries(SHARES.map((share) => [share, 0])) as Record<Share, number>;
  let left: Stretch[] = [[from, to]];
  const take = (stretches: Stretch[]): number => {
    const wanted = within(stretches, from, to);
    const rest = without(left, wanted);
    const taken = length(left) - length(rest);
    left = rest;
    return taken;
  };

  // The page asks for a copy of the game after each step, but waits for it only when a turn has begun.
  const inOrder = calls.toSorted((a, b) => a.posted - b.posted);
  let newTurn = false;
  const awaited = inOrder.filter(({ type, newTurn: begins }) => {
    if (type === "mutateLocal") newTurn = begins ?? false;
    return type !== "save" && (type !== "captureLocalCheckpoint" || newTurn);
  });
  result.handover += take(awaited.map(({ received, unpacking }) => [received, received + unpacking]));
  result.drawing += take(frames.map(({ drawing, end }) => [drawing, end]));
  result.script += take([...frames.flatMap(({ scripts }) => scripts), ...tasks]);
  for (const { posted, started, done, received, parts } of awaited) {
    result.queue += take([[posted, started]]);
    const ms = take([[started, done]]);
    const inside = Object.entries(parts).flatMap(([name, part]): [Share, number][] => [
      ["parse", part.decode + part.parse],
      [PART[name] ?? "apply", part.ms - part.decode - part.parse],
    ]);
    const known = inside.reduce((sum, [, part]) => sum + part, 0);
    // What the worker does around the engine's functions is a fraction of a millisecond.
    for (const [share, part] of inside) result[share] += ms * (part / (known || 1));
    result.handover += take([[done, received]]);
  }
  result.idle += length(left);
  return result;
}

export function measure(span: Span, what: Pick<Measured, "action" | "speed" | "view" | "warmUp" | "permanents">): Measured {
  const steps = span.calls.filter(({ type, posted }) => type === "mutateLocal" && posted < span.to);
  const board = steps.flatMap(({ parts }: Call) => parts.get_game_state ?? []);
  const engine = span.calls.filter(({ type }) => type !== "save");
  const total = span.to - span.from;
  const split = shares(span);
  const sum = Object.values(split).reduce((all, share) => all + share, 0);
  if (Math.abs(sum - total) > 1) throw new Error(`The shares add up to ${sum} ms of ${total}`);
  return {
    ...what,
    total,
    firstAnswer: Math.min(...steps.map(({ received }) => received)) - span.from,
    tail: Math.max(0, ...engine.map(({ done }) => done - span.to)),
    steps: steps.length,
    boardSize: board.at(-1)?.size ?? 0,
    shares: split,
  };
}

/** The run in the middle: its shares add up to its total, which medians of the shares would not. */
export function median(runs: Measured[]): Measured {
  return runs.toSorted((a, b) => a.total - b.total)[Math.floor((runs.length - 1) / 2)];
}

const seconds = (ms: number) => (ms / 1000).toFixed(2);

/** A table for each app: a line for each action at each speed. */
function table({ app, machine, setup, measured }: Results): { title: string; head: string[]; lines: string[][]; note: string } {
  const kinds = Map.groupBy(measured, ({ action, speed, view }) =>
    `${action}, ${view === "table" ? "table view" : `animations ${speed ? "on" : "off"}`}`);
  return {
    title: app,
    head: ["action", "seconds", "first", "each", "steps", "1st answer", "after", "permanents", "MB", ...SHARES],
    lines: [...kinds].map(([kind, all]) => {
      const counted = all.filter(({ warmUp }) => !warmUp);
      const runs = counted.length ? counted : all;
      const middle = median(runs);
      return [
        kind, seconds(middle.total), counted.length ? seconds(all[0].total) : "-", runs.map(({ total }) => seconds(total)).join(" "), String(middle.steps), seconds(middle.firstAnswer), seconds(middle.tail),
        String(middle.permanents), (middle.boardSize / 1e6).toFixed(1), ...SHARES.map((share) => seconds(middle.shares[share])),
      ];
    }),
    note: `${machine}. Loading: ${Object.entries(setup).map(([type, ms]) => `${type} ${seconds(ms)} s`).join(", ")}`,
  };
}

const escape = (text: string) => text.replaceAll("%", "%25").replaceAll("\r", "%0D").replaceAll("\n", "%0A");

/** GitHub cuts an annotation at 4096 characters and keeps ten of a step. Anyone can read one, but not a run's log. */
export function annotate(title: string, lines: string[]): void {
  let text = "";
  let count = 0;
  const flush = () => {
    if (text) process.stdout.write(`\n::notice title=${escape(title).replaceAll(":", "%3A").replaceAll(",", "%2C")}${(count += 1) > 1 ? ` ${count}` : ""}::${escape(text.trim())}\n`);
    text = "";
  };
  for (const line of lines) {
    if (text.length + line.length > 3900) flush();
    text += `${line}\n`;
  }
  flush();
}

function print(markdown: string[]): void {
  const summary = process.env.GITHUB_STEP_SUMMARY;
  if (summary) appendFileSync(summary, `${markdown.join("\n")}\n`);
  else process.stdout.write(`${markdown.join("\n")}\n`);
}

function main(folder: string): void {
  if (folder.endsWith(".txt")) {
    const text = readFileSync(folder, "utf8");
    annotate(basename(folder, ".txt"), text.split("\n"));
    print(["```", text, "```"]);
    return;
  }
  const markdown: string[] = [];
  for (const file of readdirSync(folder).filter((name) => name.endsWith(".json")).sort()) {
    const { title, head, lines, note } = table(JSON.parse(readFileSync(join(folder, file), "utf8")) as Results);
    markdown.push(`### ${title}`, "", note, "", `| ${head.join(" | ")} |`, `|${head.map(() => "---").join("|")}|`, ...lines.map((line) => `| ${line.join(" | ")} |`), "");
    annotate(`Speed ${basename(file, ".json")}`, [note, head.join("\t"), ...lines.map((line) => line.join("\t"))]);
  }
  markdown.push(
    "Seconds from the click until the board shows the result and takes the next click: the median run and its shares, which add up to it.", "",
    ...SHARES.map((share) => `- **${share}**: ${MEANING[share]}`),
    "- **first**: the first of its kind, not counted. **each**: those that count, in their order. **after**: the engine's worker went on for so long",
  );
  print(markdown);
}

if (process.argv[1] === fileURLToPath(import.meta.url)) main(process.argv[2]);
