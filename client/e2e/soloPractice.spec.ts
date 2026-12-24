// Solo practice from the home page to the board, on the real WASM engine. Each game is started through the screens a
// player uses. Only the app's own server is reached: no card pictures, and a short card list, unless SOLO_APP_CARDS is
// set, which plays on the card list that the built app ships with.
//
// The decks are a one-mana commander and basic lands, so every opening hand can play a land and cast a spell.
/// <reference lib="dom" />
/// <reference lib="es2024.promise" />
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { expect, test, type CDPSession, type Locator, type Page } from "@playwright/test";
import type { GameState, PhaseStop, TrustedGameStateEnvelope } from "../src/adapter/types.ts";
import type { CardReport } from "../src/services/cardReports.ts";
import { expectReach44 } from "./hitTargetReach";

const read = (path: string) => readFileSync(new URL(path, import.meta.url), "utf8");

/** Engine card exports that the repository already holds, and the opponents' commander, which it does not. */
function cardDatabase(): Record<string, unknown> {
  const wanted = [
    "counterspell", "forest", "island", "isamaru, hound of konda", "mountain", "plains", "planar nexus", "swamp",
    "swords to plowshares", "wrath of god",
  ];
  const cards = JSON.parse(read("./soloPractice.cards.json")) as Record<string, unknown>;
  for (const letter of new Set(wanted.map((name) => name[0]))) {
    for (const line of read(`../../crates/engine/tests/fixtures/integration_cards/${letter}.jsonl`).trim().split("\n")) {
      const { key, card } = JSON.parse(line) as { key: string; card: unknown };
      if (wanted.includes(key)) cards[key] = card;
    }
  }
  expect(Object.keys(cards)).toHaveLength(wanted.length + 1);
  return cards;
}

/** The app's card data: under its own name for each content in the solo download, under one name in a plain build. */
const CARD_DATA = /\/card-data(-[0-9a-f]{16})?\.json$/;

const DOGS = "Commander\n1 Isamaru, Hound of Konda\n\nDeck\n99 Plains";
const DOGS_WITH_UNSUPPORTED = "Commander\n1 Isamaru, Hound of Konda\n\nDeck\n1 Planar Nexus\n98 Plains";
const PLAYER = 0;
const COMMANDER = "Isamaru, Hound of Konda";

async function openHome(page: Page, animationSpeedMultiplier = 0, phaseStops: PhaseStop[] = []) {
  await page.route((url) => url.hostname !== "127.0.0.1", (route) => route.abort());
  await page.route("**/scryfall-data.json", (route) => route.fulfill({ json: {} }));
  await page.route("**/scryfall-sets.json", (route) => route.fulfill({ json: {} }));
  if (!process.env.SOLO_APP_CARDS) {
    const cards = cardDatabase();
    await page.route(CARD_DATA, (route) => route.fulfill({ json: cards }));
  }
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.addInitScript(({ animationSpeedMultiplier, phaseStops }) => {
    // Take the plain download, as a browser without a "save as" window does.
    Object.defineProperty(window, "showSaveFilePicker", { value: undefined });
    if (localStorage.getItem("phase-preferences")) return;
    localStorage.setItem("phase-preferences", JSON.stringify({ version: 43, state: {
      language: "en", nativeEngineEnabled: false, animationSpeedMultiplier, phaseStops, soloView: "classic",
      masterVolume: 0, sfxVolume: 0, musicVolume: 0,
    } }));
  }, { animationSpeedMultiplier, phaseStops });
  await page.goto("/");
}

async function chooseDeck(page: Page, name: string, list: string) {
  await page.getByRole("button", { name: /^Solo Practice/ }).click();
  await page.getByRole("button", { name: /Import Deck/ }).first().click();
  await page.getByPlaceholder("Deck name").fill(name);
  await page.getByPlaceholder(/Paste deck list here/).fill(list);
  await page.getByRole("button", { name: "Import", exact: true }).click();
  await expect(page.getByRole("heading", { name, exact: true })).toBeVisible();
}

/** Add an event on the setup page. The app fills in the card for what happens. */
async function addEvent(page: Page, whatHappens: string, afterTurn: number) {
  await page.getByRole("button", { name: "Add event", exact: true }).click();
  const row = page.getByRole("list", { name: "Events (optional)" }).getByRole("listitem").last();
  await row.getByRole("button", { name: "What happens" }).click();
  await page.getByRole("option", { name: whatHappens, exact: true }).click();
  // What happens decides which turns the field takes.
  await row.getByRole("spinbutton", { name: "After my turn" }).fill(String(afterTurn));
}

const gameId = (page: Page) => new URL(page.url()).pathname.split("/").at(-1)!;

/** The turns of three opponents come before the player's next one, on a runner that draws without a graphics card. */
const MY_TURN = 180_000;

/** The engine's own list of the scheduled events: a save has it, the state that the app reads does not. */
type SavedEvents = { scheduled_events?: { stage: { type: "Waiting" | "Dealt" | "Played" } }[] };

/**
 * The engine's own record of a game, as the app last saved it, and of that only `part` where one is given: a whole
 * game is several megabytes, and handing it to the test holds the page up for longer than a turn's step.
 */
async function readSave(page: Page, id: string, part?: "moment"): Promise<unknown> {
  return page.evaluate(async ({ key, part }) => {
    // Opening a database that is not there would create it, empty, before the app does.
    if (!(await indexedDB.databases()).some(({ name }) => name === "phase-game-state")) return undefined;
    const { promise, resolve, reject } = Promise.withResolvers<TrustedGameStateEnvelope | undefined>();
    const open = indexedDB.open("phase-game-state");
    open.onerror = () => reject(open.error);
    open.onsuccess = () => {
      const request = open.result.transaction("phase-game-state").objectStore("phase-game-state").get(key);
      request.onsuccess = () => resolve(request.result);
      request.onerror = () => reject(request.error);
      open.result.close();
    };
    const state = (await promise)?.state;
    if (!state || !part) return state;
    const { turn_number, active_player, phase, waiting_for, scheduled_events = [] } = state as typeof state & SavedEvents;
    return {
      turn_number, active_player, phase, waiting_for,
      permanents: state.battlefield.length,
      stack: state.stack.map(({ source_id }) => state.objects[source_id]?.name ?? "a card that is gone"),
      events: scheduled_events.map(({ stage }) => stage.type),
    };
  }, { key: `phase-game:${id}`, part });
}

const savedGame = (page: Page, id = gameId(page)) => readSave(page, id) as Promise<GameState | undefined>;

/** What to wait for in the game on screen. */
type Moment = Pick<GameState, "turn_number" | "active_player" | "phase" | "waiting_for"> & {
  permanents: number;
  /** The names of the cards on the stack. */
  stack: string[];
  /** How far each scheduled event has come, in the order of the list. */
  events: string[];
};
const moment = (page: Page) => readSave(page, gameId(page), "moment") as Promise<Moment | undefined>;

const opponentIds = (state: GameState) => state.players.map(({ id }) => id).filter((id) => id !== PLAYER);
const permanents = (state: GameState, controller: number) =>
  state.battlefield.map((id) => state.objects[id]).filter((object) => object.controller === controller);
const landCount = (state: GameState, controller: number) =>
  permanents(state, controller).filter((object) => object.card_types.core_types.includes("Land")).length;
/** What each opponent has on the battlefield: lands, and anything else. */
const opponentBoards = (state: GameState) => opponentIds(state).map((id) => {
  const lands = landCount(state, id);
  return { lands, others: permanents(state, id).length - lands };
});

/** The names of the cards the player brought: the deck this game was dealt. */
const deck = (state: GameState) =>
  Object.values(state.objects).filter(({ owner }) => owner === PLAYER).map(({ name }) => name).sort();

/** What is no fault but worth knowing: it goes into the run's summary. */
const saw = (text: string) => test.info().annotations.push({ type: "saw", description: text });

const undo = (page: Page) => page.locator("[data-undo-button]");
const isMyMainPhase = (state: Moment | undefined) =>
  state?.active_player === PLAYER && state.phase === "PreCombatMain"
  && state.waiting_for.type === "Priority" && state.waiting_for.data.player === PLAYER;

// For a failed test, what the game was doing: the page's own errors, and the game as last saved.
const pageErrors: string[] = [];
test.beforeEach(({ page }) => {
  pageErrors.length = 0;
  page.on("pageerror", (error) => pageErrors.push(error.message));
  page.on("console", (message) => { if (message.type() === "error") pageErrors.push(message.text()); });
});
test.afterEach(async ({ page }, testInfo) => {
  if (testInfo.status === testInfo.expectedStatus) return;
  const state = await savedGame(page).catch(() => undefined);
  const game = state && {
    turn: state.turn_number, active: state.active_player, phase: state.phase, waitingFor: state.waiting_for,
    stack: state.stack.length, permanents: state.players.map(({ id }) => permanents(state, id).map(({ name }) => name)),
  };
  // Playwright blocks service workers by answering a registration with nothing, which the app then reports.
  const errors = pageErrors.filter((text) => !/net::ERR_FAILED|Service worker registration failed/.test(text)).slice(-8);
  await testInfo.attach("game", { body: JSON.stringify({ url: page.url(), errors, game }), contentType: "application/json" });
});

/**
 * Go through what the game shows before the opening hand, and give the hand's panel. Who begins is random: the roll
 * waits for a click (it is left out when animations are off), and a player who wins it is asked who takes the first turn.
 */
async function openingHand(page: Page): Promise<Locator> {
  const panel = page.getByRole("dialog", { name: "Review your opening hand" });
  const questions = [page.getByRole("button", { name: /^(Click|Tap) to continue$/ }), page.getByRole("button", { name: /^Play First/ })];
  await expect(async () => {
    for (const answer of questions) {
      if (!(await answer.isVisible())) continue;
      await answer.click({ timeout: 2000 });
      await expect(answer).toBeHidden();
    }
    await expect(panel.getByRole("button", { name: "Keep Hand", exact: true })).toBeVisible({ timeout: 500 });
  }).toPass({ timeout: 60_000 });
  return panel;
}

async function keepHand(page: Page) {
  await (await openingHand(page)).getByRole("button", { name: "Keep Hand", exact: true }).click();
}

/** Wait for the player's own main phase, in the saved game and on the board, and give the saved game there. */
async function myMainPhase(page: Page, afterTurn = 0): Promise<GameState> {
  await expect.poll(async () => {
    const now = await moment(page);
    return isMyMainPhase(now) && now!.turn_number > afterTurn;
  }, { timeout: MY_TURN, intervals: [500] }).toBe(true);
  // A continued game was saved in this phase before the page has loaded it.
  await expect(page.getByRole("button", { name: "End turn", exact: true })).toBeEnabled({ timeout: 60_000 });
  return (await savedGame(page))!;
}

async function startSolo(page: Page, opponents: 1 | 2 | 3, start = "Start Practice"): Promise<GameState> {
  await page.getByRole("radio", { name: String(opponents), exact: true }).click();
  await page.getByRole("button", { name: start, exact: true }).click({ timeout: 60_000 });
  await keepHand(page);
  return myMainPhase(page);
}

/** A land on every turn, too: a player who never plays one has a card to discard at the end of the turn. */
async function playLand(page: Page) {
  const played = (await moment(page))!.permanents + 1;
  const card = page.locator("[data-hand-card]").first();
  for (let attempt = 1; ; attempt += 1) {
    // Rest on the card first, as a player does. It lifts under the pointer, and without animations it does so at once:
    // the second click of a double-click that arrives together with the pointer would miss it.
    await card.hover();
    await page.waitForTimeout(400);
    await card.dblclick();
    try {
      await expect.poll(async () => (await moment(page))!.permanents, { timeout: 10_000 }).toBe(played);
      return;
    } catch (error) {
      if (attempt === 3) throw error;
      saw(`double-click ${attempt} on a hand card played no land`);
    }
  }
}

/** Play a land and cast the commander with it, on the player's first turn. */
async function castCommander(page: Page) {
  await playLand(page);
  await page.getByTitle(/^Cast Isamaru, Hound of Konda/).dblclick();
  await expect.poll(async () => permanents((await savedGame(page))!, PLAYER).map(({ name }) => name).sort())
    .toEqual([COMMANDER, "Plains"]);
}

async function endTurn(page: Page): Promise<GameState> {
  const { turn_number } = (await moment(page))!;
  await page.getByRole("button", { name: "End turn", exact: true }).click();
  return myMainPhase(page, turn_number);
}

test("plays a land and a spell, takes the spell back, and passes three turns", async ({ page }) => {
  await openHome(page);
  await chooseDeck(page, "Dogs", DOGS);
  let state = await startSolo(page, 1);
  const turnsBefore = opponentBoards(state)[0].lands;

  await castCommander(page);

  await undo(page).click();
  await expect.poll(async () => permanents((await savedGame(page))!, PLAYER).map(({ name, tapped }) => ({ name, tapped })))
    .toEqual([{ name: "Plains", tapped: false }]);

  state = await endTurn(page);
  for (let turn = 1; turn < 3; turn += 1) {
    await playLand(page);
    state = await endTurn(page);
  }

  saw(turnsBefore ? "the opponent went first" : "the player went first");
  // A land for each turn it has had, and it had one more if it went first.
  expect(turnsBefore).toBeLessThanOrEqual(1);
  expect(opponentBoards(state)).toEqual([{ lands: turnsBefore + 3, others: 0 }]);
});

test("a reload in the middle of a game keeps the game and its three opponents", async ({ page }) => {
  await openHome(page);
  await chooseDeck(page, "Dogs", DOGS);
  await startSolo(page, 3);
  await playLand(page);
  const before = await endTurn(page);
  const url = page.url();

  await page.reload();

  await expect(page.getByTestId("player-area-0")).toBeVisible({ timeout: 60_000 });
  expect(page.url()).toBe(url);
  const resumed = await myMainPhase(page);
  expect.soft(resumed.turn_number).toBe(before.turn_number);
  expect.soft(resumed.players.map(({ id, hand, library, life }) => ({ id, hand, library, life })))
    .toEqual(before.players.map(({ id, hand, library, life }) => ({ id, hand, library, life })));
  expect.soft([...resumed.battlefield].sort()).toEqual([...before.battlefield].sort());

  // The opponents still do what they did: a land each turn, and nothing else.
  await playLand(page);
  const after = await endTurn(page);
  expect(opponentBoards(after)).toEqual(opponentBoards(before).map(({ lands }) => ({ lands: lands + 1, others: 0 })));
});

/** Count the page's calls to the engine, by kind, and time each with its wait behind other calls. */
async function timeEngineCalls(page: Page) {
  await page.addInitScript(() => {
    const calls: Record<string, [number, number]> = {};
    Object.assign(window, { engineCalls: calls });
    const sent = new WeakMap<Worker, Map<number, [string, number]>>();
    const { postMessage } = Worker.prototype;
    Worker.prototype.postMessage = function (this: Worker, message: { id?: number; type?: string }, transfer?: Transferable[]) {
      if (typeof message?.id === "number") {
        let open = sent.get(this);
        if (!open) {
          open = new Map();
          sent.set(this, open);
          this.addEventListener("message", ({ data }: MessageEvent<{ id?: number }>) => {
            const call = open!.get(data.id ?? -1);
            if (!call) return;
            open!.delete(data.id ?? -1);
            const total = (calls[call[0]] ??= [0, 0]);
            total[0] += 1;
            total[1] += performance.now() - call[1];
          });
        }
        open.set(message.id, [message.type ?? "save", performance.now()]);
      }
      Reflect.apply(postMessage, this, transfer ? [message, transfer] : [message]);
    } as typeof postMessage;
  });
}

/** Everything the page has done so far, in milliseconds: its main thread's work by kind, and its calls to the engine. */
async function workDone(page: Page, chrome: CDPSession): Promise<Record<string, [number, number]>> {
  const { metrics } = await chrome.send("Performance.getMetrics");
  const seconds = (name: string) => metrics.find((metric) => metric.name === name)?.value ?? 0;
  const calls = await page.evaluate(() => (window as unknown as { engineCalls: Record<string, [number, number]> }).engineCalls);
  return {
    "page busy": [1, seconds("TaskDuration") * 1000],
    "of that script": [1, seconds("ScriptDuration") * 1000],
    "of that style and layout": [1, (seconds("RecalcStyleDuration") + seconds("LayoutDuration")) * 1000],
    ...calls,
  };
}

test("three do-nothing opponents take their turns", async ({ page }) => {
  await timeEngineCalls(page);
  await openHome(page, 1);
  await chooseDeck(page, "Dogs", DOGS);
  await startSolo(page, 3);
  const chrome = await page.context().newCDPSession(page);
  await chrome.send("Performance.enable");
  // As the other tests see the game, and with the animations that most players see.
  for (const reducedMotion of ["reduce", "no-preference"] as const) {
    await page.emulateMedia({ reducedMotion });
    await playLand(page);
    const before = await workDone(page, chrome);
    const from = Date.now();
    const after = await endTurn(page);
    const seconds = (Date.now() - from) / 1000;
    const spent = Object.entries(await workDone(page, chrome))
      .map(([what, [count, ms]]) => [what, count - (before[what]?.[0] ?? 0), ms - (before[what]?.[1] ?? 0)] as const)
      .filter(([, , ms]) => ms >= 50)
      .map(([what, count, ms]) => `${what} ${count > 0 ? `${count}x ` : ""}${(ms / 1000).toFixed(1)} s`);
    saw(`${seconds.toFixed(1)} s from End turn to the next main phase (motion: ${reducedMotion}). ${spent.join("; ")}`);
    expect.soft(opponentBoards(after).map(({ others }) => others)).toEqual([0, 0, 0]);
  }
});

test("Undo after the opponents' turns goes back to the player's last decision and stays there, with Auto-pass on", async ({ page }) => {
  await openHome(page, 1);
  await chooseDeck(page, "Dogs", DOGS);
  const decision = await startSolo(page, 3);
  await playLand(page);
  // Auto-pass ends the turn by itself, so the land was the last thing the player decided.
  await page.getByTestId("bar-mode-chip").filter({ visible: true }).click();
  await page.getByRole("menuitemradio", { name: /^Auto-pass/ }).click();
  // The opponents' turns come in one call, and the game is saved after it.
  await expect.poll(async () => (await moment(page))!.turn_number, { intervals: [100] }).not.toBe(decision.turn_number);
  await undo(page).click();

  const backAtDecision = async () => {
    const now = await moment(page);
    return now && { turn: now.turn_number, main: isMyMainPhase(now), board: now.permanents };
  };
  const expected = { turn: decision.turn_number, main: true, board: decision.battlefield.length };
  await expect.poll(backAtDecision).toEqual(expected);
  // Nothing plays on from there by itself.
  for (let second = 0; second < 5; second += 1) {
    await page.waitForTimeout(1000);
    expect(await backAtDecision()).toEqual(expected);
  }
});

test("names an unsupported card before the start, and Play anyway starts the game", async ({ page }) => {
  await openHome(page);
  await chooseDeck(page, "Nexus", DOGS_WITH_UNSUPPORTED);

  await expect(page.getByRole("list", { name: "1 card may not work correctly" })).toContainText("Planar Nexus");
  await expect(page.getByRole("button", { name: "Start Practice", exact: true })).toHaveCount(0);

  const state = await startSolo(page, 1, "Play anyway");
  expect(Object.values(state.objects).filter(({ name, owner }) => owner === PLAYER && name === "Planar Nexus")).toHaveLength(1);
});

test.describe("a deck under the names printed on alternate-art cards", () => {
  test.skip(!process.env.SOLO_APP_CARDS, "Only the solo download is built with card data.");
  const REAL_NAMES = ["Halo Fountain", "Horizon Canopy", "Trostani, Selesnya's Voice"];

  test("is imported as the real cards and starts with its commander", async ({ page }) => {
    await openHome(page);
    await chooseDeck(page, "Miku", [
      "Commander", "1 Miku, Song of the People (SLD) 2429", "",
      "Deck", "1 Bag End (LTC) 366", "1 Cascade of Song (SLD) 2431", "49 Forest", "48 Plains",
    ].join("\n"));
    await expect(page.getByRole("button", { name: "Start Practice", exact: true })).toBeEnabled({ timeout: 60_000 });
    await expect(page.getByText(/(isn|aren)'t in the card list/)).toHaveCount(0);

    const state = await startSolo(page, 1);

    const inCommandZone = Object.values(state.objects).filter(({ owner, zone }) => owner === PLAYER && zone === "Command");
    expect(inCommandZone.map(({ name }) => name)).toEqual(["Trostani, Selesnya's Voice"]);
    expect(deck(state)).toHaveLength(100);
    expect(deck(state).filter((name) => name !== "Forest" && name !== "Plains")).toEqual(REAL_NAMES);
  });

  test("is repaired where an older download saved it, commander included", async ({ page }) => {
    await openHome(page);
    const key = "phase-deck:Older";
    await page.evaluate((key) => localStorage.setItem(key, JSON.stringify({
      // An unmarked list, as the import left it: it could not tell that Miku can be the commander.
      main: [
        { count: 1, name: "Miku, Song of the People", sourcePrinting: { setCode: "sld", collectorNumber: "2429" } },
        { count: 1, name: "Bag End", sourcePrinting: { setCode: "ltc", collectorNumber: "366" } },
        { count: 1, name: "Cascade of Song", sourcePrinting: { setCode: "sld", collectorNumber: "2431" } },
        { count: 97, name: "Forest" },
      ],
      sideboard: [],
    })), key);

    await page.reload();

    await expect.poll(() => page.evaluate((key) => JSON.parse(localStorage.getItem(key)!), key), { timeout: 60_000 }).toMatchObject({
      main: [
        { count: 1, name: "Horizon Canopy", sourcePrinting: { setCode: "ltc", collectorNumber: "366" } },
        { count: 1, name: "Halo Fountain", sourcePrinting: { setCode: "sld", collectorNumber: "2431" } },
        { count: 97, name: "Forest" },
      ],
      commander: [{ name: "Trostani, Selesnya's Voice", sourcePrinting: { setCode: "sld", collectorNumber: "2429" } }],
    });
  });
});

/** The board's Solo menu; each layout of the board has its own chip for it. */
async function chooseInSoloMenu(page: Page, item: string) {
  await page.getByRole("button", { name: "Solo", exact: true }).filter({ visible: true }).click();
  await page.getByRole("menuitem", { name: item, exact: true }).click();
}

test("New shuffle deals the same deck again, at once over the opening hand and after a question later", async ({ page }) => {
  await openHome(page);
  await chooseDeck(page, "Dogs", DOGS);
  await page.getByRole("radio", { name: "2", exact: true }).click();
  await page.getByRole("button", { name: "Start Practice", exact: true }).click({ timeout: 60_000 });
  const ids = [];

  for (let press = 0; press < 2; press += 1) {
    const panel = await openingHand(page);
    ids.push(gameId(page));
    await panel.getByRole("button", { name: "New shuffle", exact: true }).click();
    await expect.poll(() => gameId(page)).not.toBe(ids.at(-1));
  }
  await keepHand(page);
  const first = await myMainPhase(page);
  ids.push(gameId(page));

  await chooseInSoloMenu(page, "New shuffle");
  const question = page.getByRole("alertdialog");
  await question.getByRole("button", { name: "Cancel", exact: true }).click();
  expect(gameId(page)).toBe(ids.at(-1));
  await chooseInSoloMenu(page, "New shuffle");
  await question.getByRole("button", { name: "New shuffle", exact: true }).click();
  await expect.poll(() => gameId(page)).not.toBe(ids.at(-1));
  await keepHand(page);
  const second = await myMainPhase(page);

  expect.soft(new Set([...ids, gameId(page)]).size).toBe(4);
  expect.soft(deck(second)).toEqual(deck(first));
  expect.soft(deck(second)).toHaveLength(100);
  expect.soft(opponentIds(second)).toEqual(opponentIds(first));
  expect.soft(permanents(second, PLAYER)).toEqual([]);
  // The games left behind are gone, and the home page continues the last one.
  for (const id of ids) await expect.soft.poll(() => savedGame(page, id)).toBeUndefined();
  const current = gameId(page);
  await page.goto("/");
  await page.getByRole("button", { name: /Resume Game/ }).click();
  await expect.poll(() => gameId(page)).toBe(current);
  expect((await myMainPhase(page)).turn_number).toBe(second.turn_number);
});

test("New shuffle keeps the game's own deck after another deck was made active", async ({ page }) => {
  await openHome(page);
  await chooseDeck(page, "Dogs", DOGS);
  const first = await startSolo(page, 1);
  const dogs = gameId(page);

  await page.goto("/");
  await chooseDeck(page, "Nexus", DOGS_WITH_UNSUPPORTED);
  await expect(page.getByText("Planar Nexus").first()).toBeVisible();
  await page.goto("/");
  await page.getByRole("button", { name: /Resume Game/ }).click();
  await expect.poll(() => gameId(page)).toBe(dogs);
  await myMainPhase(page);
  await chooseInSoloMenu(page, "New shuffle");
  await page.getByRole("alertdialog").getByRole("button", { name: "New shuffle", exact: true }).click();
  await expect.poll(() => gameId(page)).not.toBe(dogs);
  await keepHand(page);

  const second = await myMainPhase(page);
  expect.soft(deck(second)).toEqual(deck(first));
  expect(deck(second)).not.toContain("Planar Nexus");
});

/** Compare the Events list of the Solo menu: the player's own turn, and each event with what the app says about it. */
async function expectEvents(page: Page, ownTurn: number, events: [event: string, status: string][]) {
  await chooseInSoloMenu(page, "Events");
  const dialog = page.getByRole("dialog", { name: "Events", exact: true });
  await expect.soft(dialog).toContainText(`Your latest turn: ${ownTurn}`);
  await expect.soft(dialog.getByRole("listitem")).toHaveText(events.map((texts) => texts.join("")));
  await dialog.getByRole("button", { name: "Close Events", exact: true }).click();
  await expect(dialog).toBeHidden();
}

/** Start a game against one opponent with one event, and give the player's first turn. */
async function startWithEvent(page: Page, whatHappens: string, afterTurn: number) {
  // The app ends the player's turn by itself once nothing is left to do in it, unless they stop there.
  await openHome(page, 0, [{ phase: "PreCombatMain", scope: "OwnTurn" }]);
  await chooseDeck(page, "Dogs", DOGS);
  await addEvent(page, whatHappens, afterTurn);
  await startSolo(page, 1);
}

/**
 * End the turn and give the game where it next needs the player: at a spell on the stack, at a question, or at their own
 * main phase. The app passes for them in every other window, as a deck of Plains leaves nothing to do there. Nothing in
 * between is waited for, as the opponents' turns can pass without a save.
 */
async function endTurnUntilAsked(page: Page): Promise<Moment> {
  const { turn_number } = (await moment(page))!;
  await page.getByRole("button", { name: "End turn", exact: true }).click();
  let stop: Moment | undefined;
  await expect.poll(async () => {
    const now = await moment(page);
    if (!now || (now.waiting_for.data as { player?: number } | undefined)?.player !== PLAYER) return false;
    if (now.waiting_for.type !== "Priority" || now.stack.length > 0 || (isMyMainPhase(now) && now.turn_number > turn_number)) stop = now;
    return stop !== undefined;
  }, { message: "the game goes on to a spell, a question or the player's next turn", timeout: MY_TURN, intervals: [250] }).toBe(true);
  return stop!;
}

/**
 * End the turn, after which the game's only event is due. The game stops at the opponent's `card`, although the player has
 * no answer to it; they let it resolve, and it takes the commander from the battlefield.
 */
async function loseCommanderTo(page: Page, card: string) {
  const { turn_number } = (await moment(page))!;
  const atSpell = await endTurnUntilAsked(page);
  // A card that is not cast leaves the event waiting and the stack empty; one that the game does not stop at has gone to
  // the question about the commander.
  expect({ events: atSpell.events, stack: atSpell.stack, asked: atSpell.waiting_for.type },
    `an opponent casts ${card} right after this turn, and the game stops for the player`)
    .toEqual({ events: ["Played"], stack: [card], asked: "Priority" });
  await expect(page.locator("[data-stack-entry]").and(page.getByRole("group", { name: card, exact: true }))).toBeVisible();
  // A window that the app passes by itself can be saved too, but it is over at once.
  await page.waitForTimeout(2000);
  expect(await moment(page), `the game waits at ${card} until the player passes`).toEqual(atSpell);
  await page.getByRole("button", { name: "Resolve", exact: true }).filter({ visible: true }).click();

  const question = page.getByTestId("commander-zone-choice-dialog");
  await expect(question).toContainText(COMMANDER);
  await question.getByRole("button", { name: "Command Zone", exact: true }).click();
  await myMainPhase(page, turn_number);
}

/** One copy of the event's card, used up, and an opponent's turn more that brings no second one. */
async function expectCastOnce(page: Page, card: string) {
  await playLand(page);
  const { events, waiting_for } = await endTurnUntilAsked(page);
  expect.soft({ events, asked: waiting_for.type }, "nothing comes after the next turn").toEqual({ events: ["Played"], asked: "Priority" });
  const copies = Object.values((await savedGame(page))!.objects).filter(({ name }) => name === card);
  expect(copies.map(({ owner, zone }) => ({ opponents: owner !== PLAYER, zone }))).toEqual([{ opponents: true, zone: "Graveyard" }]);
}

test("an opponent casts the event that was added before the game, and New shuffle starts with it again", async ({ page }) => {
  await startWithEvent(page, "Remove my commander", 1);
  await expectEvents(page, 1, [["After your turn 1: Swords to Plowshares", "Waiting"]]);
  await castCommander(page);

  await loseCommanderTo(page, "Swords to Plowshares");

  await expectEvents(page, 2, [["After your turn 1: Swords to Plowshares", "Cast after your turn 1"]]);
  await expectCastOnce(page, "Swords to Plowshares");

  const before = gameId(page);
  await chooseInSoloMenu(page, "New shuffle");
  await page.getByRole("alertdialog").getByRole("button", { name: "New shuffle", exact: true }).click();
  await expect.poll(() => gameId(page)).not.toBe(before);
  await keepHand(page);
  await myMainPhase(page);
  await expectEvents(page, 1, [["After your turn 1: Swords to Plowshares", "Waiting"]]);
});

test("an event still comes, once, when the page is reloaded before it is due", async ({ page }) => {
  await startWithEvent(page, "Board wipe", 2);
  await castCommander(page);
  const { events } = await endTurnUntilAsked(page);
  expect(events, "nothing is due after the first turn").toEqual(["Waiting"]);

  await page.reload();

  await myMainPhase(page);
  await expectEvents(page, 2, [["After your turn 2: Wrath of God", "Waiting"]]);
  await playLand(page);
  await loseCommanderTo(page, "Wrath of God");
  await expectCastOnce(page, "Wrath of God");
});

test("an event comes again, once, after Undo has gone back to before it", async ({ page }) => {
  await startWithEvent(page, "Remove my commander", 1);
  await castCommander(page);
  const decision = (await moment(page))!;
  await loseCommanderTo(page, "Swords to Plowshares");

  // Back over where the commander goes, the pass at the spell, and End turn.
  let now = (await moment(page))!;
  for (let presses = 1; !isMyMainPhase(now) || now.turn_number !== decision.turn_number; presses += 1) {
    expect(presses, "Undo goes back to the turn before the event in a few presses").toBeLessThan(6);
    // The question lies over the Undo button until it is moved aside.
    if (now.waiting_for.type === "CommanderZoneChoice") {
      await page.getByRole("button", { name: "Move dialog out of the way", exact: true }).click();
    }
    await undo(page).click();
    await expect.poll(() => moment(page), { message: `press ${presses} of Undo changes the saved game` }).not.toEqual(now);
    now = (await moment(page))!;
  }
  expect(now).toMatchObject({ permanents: decision.permanents, events: ["Waiting"] });
  await expectEvents(page, 1, [["After your turn 1: Swords to Plowshares", "Waiting"]]);

  await loseCommanderTo(page, "Swords to Plowshares");
  await expectCastOnce(page, "Swords to Plowshares");
});

test("an opponent counters the commander, which can go back to the command zone", async ({ page }) => {
  await startWithEvent(page, "Counter my commander", 0);
  await expectEvents(page, 1, [["From the start: Counterspell on your commander", "Waiting"]]);
  await playLand(page);
  await page.getByTitle(/^Cast Isamaru, Hound of Konda/).dblclick();

  // The game stops at the opponent's spell, although the player has no answer to it, until they pass by hand.
  await expect.poll(async () => {
    const { events, stack, waiting_for } = (await moment(page))!;
    return { events, stack, waiting_for };
  }, { message: "an opponent answers the commander, and the game stops for the player", timeout: 60_000 }).toEqual({
    events: ["Played"], stack: [COMMANDER, "Counterspell"], waiting_for: { type: "Priority", data: { player: PLAYER } },
  });
  const atSpell = await moment(page);
  // A window that the app passes by itself can be saved too, but it is over at once.
  await page.waitForTimeout(2000);
  expect(await moment(page), "the game waits at Counterspell until the player passes").toEqual(atSpell);
  await page.getByRole("button", { name: "Resolve", exact: true }).filter({ visible: true }).click();

  const question = page.getByTestId("commander-zone-choice-dialog");
  await expect(question).toContainText(COMMANDER);
  await question.getByRole("button", { name: "Command Zone", exact: true }).click();

  await expect.poll(async () => Object.values((await savedGame(page))!.objects).filter(({ name }) => name === COMMANDER)
    .map(({ zone }) => zone)).toEqual(["Command"]);
  await expectEvents(page, 1, [["From the start: Counterspell on your commander", "Cast in answer to your spell (your turn 1)"]]);
  await endTurn(page);
  await expectCastOnce(page, "Counterspell");
});

const reportDialog = (page: Page) => page.getByRole("dialog", { name: "This card is wrong" });

async function reportCard(page: Page, card: string, note: string) {
  await chooseInSoloMenu(page, "This card is wrong");
  const dialog = reportDialog(page);
  await dialog.getByRole("radio", { name: card, exact: true }).check();
  await dialog.getByRole("textbox", { name: /What went wrong/ }).fill(note);
  await dialog.getByRole("button", { name: "Save report", exact: true }).click();
  return dialog;
}

test("a wrong-card report survives a reload, downloads, and opens the reported moment again", async ({ page }) => {
  await openHome(page);
  await chooseDeck(page, "Dogs", DOGS);
  await startSolo(page, 1);
  await playLand(page);
  const reported = (await savedGame(page))!;
  await expect(await reportCard(page, "Isamaru, Hound of Konda", "It should cost more.")).toBeHidden();
  await endTurn(page);

  await page.reload();
  await myMainPhase(page);
  await chooseInSoloMenu(page, "This card is wrong");
  const [download] = await Promise.all([
    page.waitForEvent("download"),
    reportDialog(page).getByRole("button", { name: "Download all reports (1)", exact: true }).click(),
  ]);
  const reports = JSON.parse(readFileSync(await download.path(), "utf8")) as CardReport[];
  expect.soft(reports).toMatchObject([{ card: "Isamaru, Hound of Konda", note: "It should cost more.", turn: reported.turn_number }]);

  await page.goto("/");
  await page.getByRole("button", { name: "Load Game State", exact: true }).click();
  await page.getByRole("textbox").fill(reports[0].state);
  await page.getByRole("button", { name: "Load", exact: true }).click();
  await expect(page.getByTestId("player-area-0")).toBeVisible({ timeout: 60_000 });
  const reopened = await myMainPhase(page);
  const chips = await page.getByRole("button", { name: "Solo", exact: true }).count();
  saw(`a loaded report opens as ${new URL(page.url()).search}, with ${chips ? "the" : "no"} Solo menu`);
  expect.soft(reopened.turn_number).toBe(reported.turn_number);
  expect(permanents(reopened, PLAYER).map(({ name }) => name)).toEqual(["Plains"]);
});

test("a full storage is said, and deleting the reports makes room", async ({ page }) => {
  await openHome(page);
  await chooseDeck(page, "Dogs", DOGS);
  await startSolo(page, 1);
  await expect(await reportCard(page, "Plains", "first")).toBeHidden();
  const browser = await page.context().newCDPSession(page);
  const { origin } = new URL(page.url());
  await browser.send("Storage.overrideQuotaForOrigin", { origin, quotaSize: 1024 });
  // Chrome goes on with the free space it measured last, for up to half a minute.
  await page.waitForTimeout(35_000);

  const dialog = await reportCard(page, "Isamaru, Hound of Konda", "second");
  await expect(dialog.getByRole("alert")).toContainText("no storage space left");
  await expect.soft(dialog.getByRole("textbox", { name: /What went wrong/ })).toHaveValue("second");
  await dialog.getByRole("button", { name: "Delete all", exact: true }).click();
  await page.getByRole("alertdialog").getByRole("button", { name: "Delete all", exact: true }).click();
  await expect(dialog.getByRole("button", { name: /Download all reports/ })).toBeHidden();

  await browser.send("Storage.overrideQuotaForOrigin", { origin });
  await dialog.getByRole("button", { name: "Save report", exact: true }).click();
  await expect(dialog).toBeHidden();
});

/** What the Solo chip lies over, or lets lie over it. The hand runs on behind the bar, so its cards are not neighbours there. */
async function chipNeighbours(chip: Locator) {
  return chip.evaluate((element) => {
    const { left, right, top, bottom } = element.getBoundingClientRect();
    const inBar = element.closest("[data-player-bar-layout]") !== null;
    const covered = Array.from(document.querySelectorAll<HTMLElement>("button, [data-permanent-card], [data-hand-card], [data-command-card]"))
      .filter((other) => {
        const box = other.getBoundingClientRect();
        if (other === element || box.width === 0 || (inBar && other.closest("[data-hand-card]"))) return false;
        return Math.min(right, box.right) - Math.max(left, box.left) > 0.5 && Math.min(bottom, box.bottom) - Math.max(top, box.top) > 0.5;
      })
      .map((other) => other.getAttribute("aria-label") ?? other.textContent);
    const onTop = [0.1, 0.5, 0.9].every((x) => [0.1, 0.5, 0.9].every((y) =>
      element.contains(document.elementFromPoint(left + (right - left) * x, top + (bottom - top) * y))));
    return { covered, onTop, onScreen: left >= 0 && top >= 0 && right <= innerWidth && bottom <= innerHeight };
  });
}

for (const [width, height, hasTouch] of [[390, 844, true], [1280, 720, false]] as const) {
  test.describe(`${width}x${height}`, () => {
    test.use({ viewport: { width, height }, hasTouch, isMobile: hasTouch });
    test("the Solo chip keeps clear of the board and its neighbours", async ({ page }) => {
      await openHome(page);
      await chooseDeck(page, "Dogs", DOGS);
      await startSolo(page, 3);
      const chip = page.getByRole("button", { name: "Solo", exact: true }).filter({ visible: true });
      await page.screenshot({ path: test.info().outputPath("board.png") });
      await expect.soft.poll(() => chipNeighbours(chip)).toEqual({ covered: [], onTop: true, onScreen: true });
      if (hasTouch) await expectReach44(chip);
      await chip.click();
      for (const item of await page.getByRole("menuitem").all()) await expect(item).toBeInViewport({ ratio: 1 });
    });
  });
}

test.describe("in a browser that allows service workers", () => {
  // The other tests block them, which the app reports as a registration that failed.
  test.use({ serviceWorkers: "allow" });
  test("the app registers its own", async ({ page }) => {
    await openHome(page);
    await expect.poll(() => page.evaluate(async () => (await navigator.serviceWorker.getRegistration())?.scope), { timeout: 30_000 })
      .toBe(new URL("/", page.url()).href);
    expect(pageErrors.filter((text) => text.includes("Service worker"))).toEqual([]);
  });

  // The service worker keeps the card data for a month and does not ask for it again.
  test("the app takes its own card data, whatever the download before it left in the browser", async ({ page }) => {
    test.skip(!process.env.SOLO_APP_CARDS, "Only the solo download is built with card data.");
    const asked: string[] = [];
    page.on("request", (request) => { if (CARD_DATA.test(request.url())) asked.push(new URL(request.url()).pathname); });
    const kept = () => page.evaluate(async () => (await (await caches.open("card-database")).keys()).length);
    await openHome(page);
    await expect.poll(() => page.evaluate(() => navigator.serviceWorker.controller !== null), { timeout: 60_000 }).toBe(true);
    await page.reload();
    await expect.poll(kept, { timeout: 60_000 }).toBe(1);

    // As the first download left it, whose card data had one name for good, and as a later one does.
    const older = JSON.stringify({ forest: { name: "Forest" } });
    const olderNames = ["/card-data.json", `/card-data-${createHash("sha256").update(older).digest("hex").slice(0, 16)}.json`];
    await page.evaluate(async ({ older, olderNames }) => {
      const cache = await caches.open("card-database");
      for (const request of await cache.keys()) await cache.delete(request);
      for (const name of olderNames) await cache.put(name, new Response(older, { headers: { "Content-Type": "application/json" } }));
    }, { older, olderNames });
    asked.length = 0;
    await page.reload();
    await expect.poll(() => asked.length, { timeout: 60_000 }).toBeGreaterThan(0);

    const received = await page.evaluate(async (name) => {
      const digest = await crypto.subtle.digest("SHA-256", await (await fetch(name)).arrayBuffer());
      return Array.from(new Uint8Array(digest), (byte) => byte.toString(16).padStart(2, "0")).join("");
    }, asked[0]);
    const inTheDownload = createHash("sha256").update(readFileSync(new URL(`../dist${asked[0]}`, import.meta.url))).digest("hex");
    expect(received).toBe(inTheDownload);
    // Named after its content, so what this download leaves in the browser is not taken for the next one's either.
    expect(asked[0]).toBe(`/card-data-${inTheDownload.slice(0, 16)}.json`);
  });
});
