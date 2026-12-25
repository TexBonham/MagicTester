// What soloSpeed.spec.ts puts into the app's page and into its workers to see where an action's time goes. It adds
// a clock around calls that the app makes anyway: a message to a worker, a call into the engine, a JSON.parse. It also
// fixes the seed of the shuffle. The app itself is the built one, unchanged, so two builds are timed by the same clock.
/// <reference lib="dom" />
import type { Page } from "@playwright/test";

/** Milliseconds since 1970, on one clock for the page and its workers. */
type Time = number;

/** What the engine did for one request, by the function of the engine that was called. "check" is the app's own parsing. */
export interface Part {
  calls: number;
  /** With what follows. */
  ms: number;
  /** Of that, decoding the engine's JSON text into a JavaScript string, and parsing it. */
  decode: number;
  parse: number;
  /** Characters of JSON. */
  size: number;
}

/** One message from the page to a worker, and its answer. */
export interface Call {
  worker: string;
  type: string;
  /** For a move, whose it is and what it does. */
  move?: string;
  posted: Time;
  /** When the worker took it up, and for how long it unpacked it. */
  started: Time;
  unpacked: number;
  parts: Record<string, Part>;
  /** When the worker gave its answer away, when the page took that up, and for how long the page unpacked it. */
  done: Time;
  received: Time;
  unpacking: number;
  /** The move began a turn: the page then waits for the copy of the game that it asks for next. */
  newTurn?: boolean;
}

/** A frame that took the page 50 ms or longer: the scripts in it, and its drawing from `drawing` to `end`. */
export interface Frame {
  scripts: [from: Time, to: Time][];
  drawing: Time;
  end: Time;
}

export interface Span {
  /** The click, by the browser's own time stamp, and the moment when the page had drawn its result and was free again. */
  from: Time;
  to: Time;
  /** Also those that went on after it: the copy and the save of the last step. */
  calls: Call[];
  frames: Frame[];
  /** Tasks of 50 ms or longer, which are not always part of a frame. */
  tasks: [from: Time, to: Time][];
}

/** What the board has to show for an action to be over. A permanent is told by the engine's number for the card. */
export type Goal =
  | { kind: "tapped" | "onBattlefield"; id: number }
  /** How many permanents the player has gained. */
  | { kind: "gained"; count: number }
  /** What the main button says, as a regular expression that holds for either board. */
  | { kind: "button"; says: string };

interface SpeedProbe {
  arm(goal: Goal, event: "click" | "dblclick"): void;
  result(): Promise<Span>;
  quiet(ms: number): Promise<void>;
  setup: Call[];
}
type ProbedWindow = typeof window & { soloSpeed: SpeedProbe };

/** Runs in each worker, before the worker's own code. */
function workerProbe() {
  type Request = Pick<Call, "started" | "unpacked" | "parts" | "done">;
  const clock = () => performance.timeOrigin + performance.now();
  const requests = new Map<unknown, Request>();
  let request: Request | undefined;
  let inside: Part | undefined;

  const part = (name: string): Part | undefined =>
    request && (request.parts[name] ??= { calls: 0, ms: 0, decode: 0, parse: 0, size: 0 });
  const parseText = JSON.parse;
  JSON.parse = (text: string, reviver?: Parameters<typeof JSON.parse>[1]) => {
    const from = performance.now();
    const value = parseText(text, reviver) as unknown;
    const ms = performance.now() - from;
    const into = inside ?? part("check");
    if (into) {
      into.parse += ms;
      into.size += text.length;
      if (!inside) {
        into.calls += 1;
        into.ms += ms;
      }
    }
    return value;
  };

  type Callable = (...args: unknown[]) => unknown;
  /** The engine's own functions, not those that wasm-bindgen adds: they start with underscores. */
  const timed = (exports: WebAssembly.Exports) => Object.fromEntries(Object.entries(exports).map(([name, value]) => {
    if (typeof value !== "function" || name.startsWith("__")) return [name, value];
    const run = value as Callable;
    return [name, (...args: unknown[]) => {
      const outer = inside;
      const into = part(name);
      inside = into;
      const from = performance.now();
      try {
        return run(...args);
      } finally {
        if (into) {
          into.calls += 1;
          into.ms += performance.now() - from;
        }
        inside = outer;
      }
    }];
  }));
  /** The engine hands JSON over by calling JSON.parse, for which its text is first decoded. */
  const timeParsing = (imports?: WebAssembly.Imports) => {
    for (const module of Object.values(imports ?? {}) as Record<string, unknown>[]) {
      for (const name of Object.keys(module)) {
        const run = module[name] as Callable;
        if (typeof run !== "function" || !/(^|_)parse(_|$)/.test(name)) continue;
        module[name] = (...args: unknown[]) => {
          const parsedBefore = inside?.parse ?? 0;
          const from = performance.now();
          try {
            return run(...args);
          } finally {
            if (inside) inside.decode += performance.now() - from - (inside.parse - parsedBefore);
          }
        };
      }
    }
  };
  const { instantiate, instantiateStreaming } = WebAssembly;
  const wrap = (source: WebAssembly.WebAssemblyInstantiatedSource) =>
    ({ module: source.module, instance: { exports: timed(source.instance.exports) } });
  WebAssembly.instantiateStreaming = async (response, imports) => {
    timeParsing(imports);
    return wrap(await instantiateStreaming(response, imports));
  };
  WebAssembly.instantiate = (async (source: BufferSource, imports?: WebAssembly.Imports) => {
    timeParsing(imports);
    return wrap(await instantiate(source, imports));
  }) as typeof WebAssembly.instantiate;

  self.addEventListener("message", (event: MessageEvent<{ id?: unknown }>) => {
    const started = clock();
    const { id } = event.data;
    request = { started, unpacked: clock() - started, parts: {}, done: 0 };
    requests.set(id, request);
  });
  const post = self.postMessage.bind(self) as (message: unknown, transfer?: Transferable[]) => void;
  self.postMessage = ((message: { id?: unknown }, transfer?: Transferable[]) => {
    const answered = requests.get(message?.id);
    if (answered) {
      requests.delete(message.id);
      Object.assign(message, { soloSpeed: answered });
      answered.done = clock();
    }
    post(message, transfer);
  }) as typeof self.postMessage;
}

/** Runs in the page, before the app. */
function pageProbe() {
  const clock = () => performance.timeOrigin + performance.now();
  const setup: Call[] = [];
  let calls: Call[] = [];
  let frames: Frame[] = [];
  let tasks: Span["tasks"] = [];
  let open = 0;
  let busyUntil = 0;

  const workers = new Map<string, number>();
  const sent = new WeakMap<Worker, { name: string; calls: Map<unknown, Pick<Call, "type" | "move" | "posted">> }>();
  window.Worker = new Proxy(Worker, {
    construct(target, args: ConstructorParameters<typeof Worker>) {
      const worker = new target(...args);
      const file = /([\w]+)[^/]*$/.exec(String(args[0]))?.[1] ?? "?";
      const count = (workers.get(file) ?? 0) + 1;
      workers.set(file, count);
      const own = { name: count > 1 ? `${file} ${count}` : file, calls: new Map() };
      sent.set(worker, own);
      // Before the app's own listener, so that this one unpacks the message: whoever reads `data` first does.
      worker.addEventListener("message", (event: MessageEvent<{ id?: unknown; soloSpeed?: Pick<Call, "started" | "unpacked" | "parts" | "done">; data?: unknown }>) => {
        const received = clock();
        const { data } = event;
        const unpacking = clock() - received;
        const call = own.calls.get(data?.id);
        if (!call || !data.soloSpeed) return;
        own.calls.delete(data.id);
        open -= 1;
        busyUntil = clock();
        const outcome = (data.data as { outcome?: { result?: { events?: { type: string }[] } } } | null)?.outcome;
        const entry: Call = {
          worker: own.name, ...call, ...data.soloSpeed, received, unpacking,
          newTurn: outcome?.result?.events?.some(({ type }) => type === "TurnStarted") || undefined,
        };
        calls.push(entry);
        if (/^(init|loadCard|initializeGame|resumeLocalGame|restoreState)/.test(entry.type)) setup.push(entry);
      });
      return worker;
    },
  });
  const { postMessage } = Worker.prototype;
  Worker.prototype.postMessage = function (this: Worker, message: {
    id?: unknown; type?: string; seed?: number; request?: { command?: { kind?: string; actor?: number; action?: { type?: string }; proposal?: { actor?: number; action?: { type?: string } } } };
  }, transfer?: Transferable[]) {
    // The same shuffle for every build: what is in the hand decides how long the engine looks for legal actions.
    if (message?.type === "initializeGame") message.seed = 20_261_223;
    if (message?.id !== undefined) {
      const command = message.request?.command;
      const { actor, action } = command?.proposal ?? command ?? {};
      sent.get(this)?.calls.set(message.id, {
        type: message.type ?? "save",
        move: command && `${actor ?? "?"} ${action?.type ?? command.kind}`,
        posted: clock(),
      });
      open += 1;
    }
    Reflect.apply(postMessage, this, transfer ? [message, transfer] : [message]);
  } as typeof postMessage;

  const { timeOrigin } = performance;
  interface LongFrame extends PerformanceEntry { renderStart: number; scripts: PerformanceEntry[] }
  const takeFrames = (list: PerformanceEntry[]) => {
    for (const { startTime, duration, renderStart, scripts } of list as LongFrame[]) {
      const end = timeOrigin + startTime + duration;
      frames.push({
        scripts: scripts.map((script): [Time, Time] => [timeOrigin + script.startTime, timeOrigin + script.startTime + script.duration]),
        drawing: renderStart ? timeOrigin + renderStart : end,
        end,
      });
    }
  };
  const takeTasks = (list: PerformanceEntry[]) => {
    for (const { startTime, duration } of list) tasks.push([timeOrigin + startTime, timeOrigin + startTime + duration]);
  };
  const frameObserver = new PerformanceObserver((list) => takeFrames(list.getEntries()));
  frameObserver.observe({ type: "long-animation-frame" });
  const taskObserver = new PerformanceObserver((list) => takeTasks(list.getEntries()));
  taskObserver.observe({ type: "longtask" });

  /** The player's permanents, on the classic board and in the rows of the table view. */
  const mine = () => Array.from(
    document.querySelectorAll<HTMLElement>('[data-testid="player-area-0"] [data-permanent-card], section[aria-label="Your permanents"] [data-object-id]'),
    (card) => ({
      ids: (card.dataset.groupedIds ?? card.dataset.permanentCard ?? card.dataset.objectId!).split(" "),
      tapped: card.dataset.tapAngle !== undefined || /, Tapped\b/.test(card.querySelector("button")?.getAttribute("aria-label") ?? ""),
    }),
  );
  const mainButton = () => document.querySelector<HTMLElement>('[data-action-button-panel] [data-corner-slot="main"]:not(:disabled)')?.dataset.cornerFace
    ?? document.querySelector("[data-table-decision] button[data-corner-press]:not(:disabled)")?.textContent;
  const count = () => new Set(mine().flatMap(({ ids }) => ids)).size;
  let before = 0;
  const reached = (goal: Goal) => {
    // The player holds priority with nothing on the way: the button that ends the turn is offered.
    if (!document.querySelector('[data-corner-press^="endTurn"]:not(:disabled)')) return false;
    if (goal.kind === "button") return new RegExp(goal.says).test(mainButton() ?? "");
    if (goal.kind === "gained") return count() >= before + goal.count;
    const card = mine().find(({ ids }) => ids.includes(String(goal.id)));
    return card !== undefined && (goal.kind === "onBattlefield" || card.tapped);
  };
  /** The frame that shows the result is drawn, and what the page had to do after it is done. */
  const drawn = () => new Promise<void>((resolve) => {
    requestAnimationFrame(() => {
      const { port1, port2 } = new MessageChannel();
      let rounds = 0;
      port1.onmessage = () => {
        if (++rounds === 2) resolve();
        else port2.postMessage(null);
      };
      port2.postMessage(null);
    });
  });

  let outcome: Promise<Span> | undefined;
  const probe: SpeedProbe = {
    setup,
    arm(goal, event) {
      calls = [];
      frames = [];
      tasks = [];
      before = count();
      outcome = new Promise((resolve) => {
        let from = 0;
        // The goal can still be met from before the click: it has to be met again.
        let away = false;
        let over = false;
        window.addEventListener(event, ({ timeStamp }) => { from = timeOrigin + timeStamp; }, { capture: true, once: true });
        const look = () => {
          if (!from || over) return;
          if (!reached(goal)) away = true;
          else if (away) {
            over = true;
            observer.disconnect();
            clearInterval(timer);
            void drawn().then(async () => {
              const to = clock();
              // The observers report a frame only after it, in a task of its own.
              await probe.quiet(600);
              takeFrames(frameObserver.takeRecords());
              takeTasks(taskObserver.takeRecords());
              resolve({ from, to, calls, frames, tasks });
            });
          }
        };
        const observer = new MutationObserver(look);
        observer.observe(document.body, {
          subtree: true, childList: true, characterData: true,
          attributeFilter: [
            "data-tap-angle", "data-grouped-ids", "data-permanent-card", "data-object-id", "data-corner-face", "data-corner-press", "aria-label", "disabled",
          ],
        });
        // The state before the click counts too, and a click that changes nothing the observer watches.
        const timer = setInterval(look, 250);
        if (!reached(goal)) away = true;
      });
    },
    result: () => outcome!,
    async quiet(ms) {
      while (open > 0 || clock() - busyUntil < ms) await new Promise((done) => setTimeout(done, 50));
    },
  };
  Object.assign(window, { soloSpeed: probe });
}

/** Before the app's page is opened. */
export async function installProbe(page: Page): Promise<void> {
  await page.addInitScript(pageProbe);
  await page.route(/\/(engine-worker|gamePersistenceWorker)-[^/]*\.js$/, async (route) => {
    const response = await route.fetch();
    await route.fulfill({ response, body: `(${workerProbe.toString()})();\n${await response.text()}` });
  });
}

const inPage = <T,>(page: Page, run: (probe: SpeedProbe) => T) =>
  page.evaluate(`(${run.toString()})(window.soloSpeed)`) as Promise<Awaited<T>>;

/** The calls that loaded the engine, the cards and the game. */
export const setupCalls = (page: Page) => inPage(page, (probe) => probe.setup);

/** Wait until the workers have had nothing to do for this long. */
export const untilQuiet = (page: Page, ms = 600) =>
  page.evaluate((ms) => (window as ProbedWindow).soloSpeed.quiet(ms), ms);

/**
 * Time one action: from the click (or double-click) that `act` makes until the board shows `goal` and takes a click.
 * It returns when the workers are done as well, so that one action does not wait for the copy and the save of another.
 */
export async function timeAction(
  page: Page, goal: Goal, act: () => Promise<void>, event: "click" | "dblclick" = "click", limit = 240_000,
): Promise<Span> {
  await page.evaluate(([goal, event]) => (window as ProbedWindow).soloSpeed.arm(goal, event), [goal, event] as const);
  await act();
  let timer: NodeJS.Timeout | undefined;
  const late = new Promise<never>((_, reject) => {
    timer = setTimeout(() => {
      void page.evaluate(() => Array.from(document.querySelectorAll<HTMLElement>("[data-corner-face]"), (button) => button.dataset.cornerFace).join(", "))
        .then((buttons) => reject(new Error(`Not over after ${limit / 1000} s: ${JSON.stringify(goal)}. The buttons: ${buttons}`)), reject);
    }, limit);
  });
  try {
    return await Promise.race([inPage(page, (probe) => probe.result()), late]);
  } finally {
    clearTimeout(timer);
  }
}
