// Which functions an action spends its time in, by the browser's own sampling profiler. It slows the app down, so it is
// never on while an action is timed: it says how a time is shared out, not how long an action takes. Functions have
// names only in a build that keeps them (solo-speed-profile.yml).
import type { Browser, Page } from "@playwright/test";

interface TraceEvent {
  name: string;
  pid: number;
  tid: number;
  id?: string;
  args: {
    name?: string;
    data?: {
      cpuProfile?: { nodes?: { id: number; parent?: number; callFrame: { functionName: string; codeType?: string } }[]; samples?: number[] };
      timeDeltas?: number[];
    };
  };
}
interface Stack { names: string[]; ms: number; wasm: boolean }

/** A Rust name without the compiler's hash and without what its generics stand for. */
function short(name: string): string {
  let text = name.replace(/::h[0-9a-f]{16}$/, "").replace(/\[[0-9a-f]{12,16}\]/g, "");
  for (let before = ""; before !== text;) {
    before = text;
    text = text.replace(/(::)?<(?![^<>]* as )[^<>]*>/g, "");
  }
  return text.replaceAll("core::ops::function::", "").replaceAll("engine::", "").slice(0, 110) || "(no name)";
}

/** Every sample as the functions that were open, from the outermost to the one at work, for the page and for the engine's worker. */
function stacks(events: TraceEvent[]): Record<"page" | "engine", Stack[]> {
  const threads = new Map(events.filter(({ name }) => name === "thread_name").map(({ pid, tid, args }) => [`${pid} ${tid}`, args.name]));
  const result: Record<"page" | "engine", Stack[]> = { page: [], engine: [] };
  for (const { pid, tid, id } of events.filter(({ name }) => name === "Profile")) {
    const nodes = new Map<number, { parent?: number; name: string; wasm: boolean }>();
    const time = new Map<number, number>();
    for (const { args } of events.filter((event) => event.name === "ProfileChunk" && event.pid === pid && event.id === id)) {
      for (const { id: node, parent, callFrame } of args.data?.cpuProfile?.nodes ?? []) {
        nodes.set(node, { parent, name: short(callFrame.functionName), wasm: callFrame.codeType === "wasm" });
      }
      args.data?.cpuProfile?.samples?.forEach((node, index) => {
        time.set(node, (time.get(node) ?? 0) + (args.data?.timeDeltas?.[index] ?? 0) / 1000);
      });
    }
    const own = [...time].map(([node, ms]): Stack => {
      const names: string[] = [];
      let wasm = false;
      for (let at = nodes.get(node); at; at = at.parent === undefined ? undefined : nodes.get(at.parent)) {
        names.unshift(at.name);
        wasm ||= at.wasm;
      }
      return { names, ms, wasm };
    }).filter(({ names }) => !/^\((idle|root)\)$/.test(names.at(-1) ?? "(root)"));
    if (threads.get(`${pid} ${tid}`) === "CrRendererMain") result.page.push(...own);
    else if (own.some(({ wasm }) => wasm)) result.engine.push(...own);
  }
  return result;
}

function sums(found: Stack[], key: (stack: Stack) => Iterable<string>): [name: string, ms: number][] {
  const total = new Map<string, number>();
  for (const stack of found) for (const name of new Set(key(stack))) total.set(name, (total.get(name) ?? 0) + stack.ms);
  return [...total].sort((a, b) => b[1] - a[1]);
}
const all = (found: Stack[]) => found.reduce((sum, { ms }) => sum + ms, 0);
const list = (title: string, entries: [string, number][], total: number, count: number) =>
  [`${title}:`, ...entries.slice(0, count).filter(([, ms]) => ms >= total * 0.01).map(([name, ms]) => `  ${(100 * ms / total).toFixed(1)}% ${name}`)];

const WRITES_JSON = /serde_json|[Ss]erializ|serde::ser|_serde::/;
const PARSES = /^(JSON\.parse|decode|decodeText|getStringFromWasm0|__wbg_parse_\w+)$/;
/** The way from the worker's JavaScript into the engine and back. */
const PASSAGE = /shim$|^js-to-wasm|^wasm-to-js|^module\.|^\(no name\)|^\(root\)$|^wasm-function/;
const MEMORY = /malloc|calloc|realloc|dealloc|^free$|memcpy|memmove|memset|memcmp|(^|:)drop_in_place/;
const ENTRY = /^(submit_action|submit_interaction_js|submit_ai_action_proposal|get_ai_action_proposal|play_passive_seats|get_game_state|get_legal_actions_for_viewer_js|capture_local_checkpoint)$/;

/** Functions that only pass something else on. */
const WRAPPERS = /closure|::with_\w+$|^::|core::ops/;
/** What a function calls, five calls deep, each with its share of the function's own time. */
function tree(found: Stack[], root: string, least = 0.03): string[] {
  const under = found.filter(({ names }) => names.includes(root)).map((stack) => ({ ...stack, names: stack.names.slice(stack.names.indexOf(root) + 1).filter((each) => !WRAPPERS.test(each)) }));
  const total = all(under);
  const branch = (stacks: Stack[], depth: number): string[] =>
    sums(stacks.filter(({ names }) => names.length > depth), ({ names }) => [names[depth]])
      .filter(([, ms]) => ms >= total * least)
      .flatMap(([name, ms]) => [
        `  ${"  ".repeat(depth)}${(100 * ms / total).toFixed(1)}% ${name}`,
        ...(depth < 4 ? branch(stacks.filter(({ names }) => names[depth] === name), depth + 1) : []),
      ]);
  return total ? [`${root}, and what it calls:`, ...branch(under, 0)] : [];
}

const LOOPS = /hamt|bitmap|[Ii]terator|::iter(::|$)|::next$|fold|from_iter|::collect|closure|^::/;
/** Which functions go through all the cards of the game: the nearest one around the loop itself. */
function loops(found: Stack[]): string[] {
  const inLoop = found.filter(({ names }) => /hamt::Iter|bitmap::Iter/.test(names.at(-1)!));
  return list("Going through the table of all cards, by the function that does it (of the worker's time)",
    sums(inLoop, ({ names }) => [names.findLast((each) => !LOOPS.test(each)) ?? "?"]), all(found), 14);
}

function describe(name: string, { page, engine }: Record<"page" | "engine", Stack[]>): string[] {
  const inEngine = all(engine);
  const inPage = all(page);
  const lines = [`== ${name}: engine's worker at work ${inEngine.toFixed(0)} ms, page ${inPage.toFixed(0)} ms (slowed by the profiler)`];
  const entries = sums(engine, ({ names }) => [names.find((each) => ENTRY.test(each)) ?? "outside the engine's functions"]);
  for (const [entry, ms] of entries.filter(([, each]) => each >= inEngine * 0.02)) {
    const under = engine.filter(({ names }) => (names.find((each) => ENTRY.test(each)) ?? "outside the engine's functions") === entry);
    const json = under.filter(({ names }) => names.some((each) => WRITES_JSON.test(each)));
    const parse = under.filter(({ names, wasm }) => !wasm || names.some((each) => PARSES.test(each)));
    const rest = under.filter((stack) => !json.includes(stack) && !parse.includes(stack));
    lines.push(`-- ${entry}: ${(100 * ms / inEngine).toFixed(1)}% of the worker. Of it writing JSON ${(100 * all(json) / ms).toFixed(0)}%, parsing it in JavaScript ${(100 * all(parse) / ms).toFixed(0)}%, the rest ${(100 * all(rest) / ms).toFixed(0)}%, and in all of it memory ${(100 * all(under.filter(({ names }) => MEMORY.test(names.at(-1)!))) / ms).toFixed(0)}%`);
    lines.push(...list("  the rest, with what each calls", sums(rest, ({ names }) => names.slice(names.indexOf(entry) + 1).filter((each) => !PASSAGE.test(each))), ms, 24));
  }
  lines.push(...tree(engine, "engine_wasm::legal_actions_result_for_viewer"), ...loops(engine));
  lines.push(...list("Engine, each function by itself", sums(engine, ({ names }) => [names.at(-1)!]), inEngine, 25));
  lines.push(...list("Page, each function by itself", sums(page, ({ names }) => [names.at(-1)!]), inPage, 20));
  lines.push(...list("Page, with what each calls", sums(page, ({ names }) => names), inPage, 40));
  return lines;
}

/** Do something under the profiler and say, in lines of text, where the time went. */
export async function profile(browser: Browser, page: Page, name: string, act: () => Promise<unknown>): Promise<string[]> {
  await browser.startTracing(page, { categories: ["-*", "disabled-by-default-v8.cpu_profiler", "__metadata"] });
  await act();
  const { traceEvents } = JSON.parse((await browser.stopTracing()).toString()) as { traceEvents: TraceEvent[] };
  return describe(name, stacks(traceEvents));
}
