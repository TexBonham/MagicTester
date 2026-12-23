// Solo practice from the home page to the board, on the real WASM engine. Each game is started through the screens a
// player uses. Only the app's own server is reached: no card pictures, and a short card list, unless SOLO_APP_CARDS is
// set, which plays on the card list that the built app ships with.
//
// The decks are a one-mana commander and basic lands, so every opening hand can play a land and cast a spell.
/// <reference lib="dom" />
/// <reference lib="es2024.promise" />
import { readFileSync } from "node:fs";
import { expect, test, type Locator, type Page } from "@playwright/test";
import type { GameState, TrustedGameStateEnvelope } from "../src/adapter/types.ts";
import type { CardReport } from "../src/services/cardReports.ts";
import { expectReach44 } from "./hitTargetReach";

const read = (path: string) => readFileSync(new URL(path, import.meta.url), "utf8");

/** Engine card exports that the repository already holds, and the opponents' commander, which it does not. */
function cardDatabase(): Record<string, unknown> {
  const wanted = ["forest", "island", "isamaru, hound of konda", "mountain", "plains", "planar nexus", "swamp"];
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

const DOGS = "Commander\n1 Isamaru, Hound of Konda\n\nDeck\n99 Plains";
const DOGS_WITH_UNSUPPORTED = "Commander\n1 Isamaru, Hound of Konda\n\nDeck\n1 Planar Nexus\n98 Plains";
const PLAYER = 0;

async function openHome(page: Page, animationSpeedMultiplier = 0) {
  await page.route((url) => url.hostname !== "127.0.0.1", (route) => route.abort());
  await page.route("**/scryfall-data.json", (route) => route.fulfill({ json: {} }));
  await page.route("**/scryfall-sets.json", (route) => route.fulfill({ json: {} }));
  if (!process.env.SOLO_APP_CARDS) {
    const cards = cardDatabase();
    await page.route("**/card-data.json", (route) => route.fulfill({ json: cards }));
  }
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.addInitScript((animationSpeedMultiplier) => {
    // Take the plain download, as a browser without a "save as" window does.
    Object.defineProperty(window, "showSaveFilePicker", { value: undefined });
    if (localStorage.getItem("phase-preferences")) return;
    localStorage.setItem("phase-preferences", JSON.stringify({ version: 43, state: {
      language: "en", nativeEngineEnabled: false, animationSpeedMultiplier,
      masterVolume: 0, sfxVolume: 0, musicVolume: 0,
    } }));
  }, animationSpeedMultiplier);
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

const gameId = (page: Page) => new URL(page.url()).pathname.split("/").at(-1)!;

/** The engine's own record of the game on screen, as the app last saved it. */
async function savedGame(page: Page, id = gameId(page)): Promise<GameState | undefined> {
  const envelope = await page.evaluate(async (key) => {
    // Opening a database that is not there would create it, empty, before the app does.
    if (!(await indexedDB.databases()).some(({ name }) => name === "phase-game-state")) return undefined;
    const { promise, resolve, reject } = Promise.withResolvers<unknown>();
    const open = indexedDB.open("phase-game-state");
    open.onerror = () => reject(open.error);
    open.onsuccess = () => {
      const request = open.result.transaction("phase-game-state").objectStore("phase-game-state").get(key);
      request.onsuccess = () => resolve(request.result);
      request.onerror = () => reject(request.error);
      open.result.close();
    };
    return promise;
  }, `phase-game:${id}`);
  return (envelope as TrustedGameStateEnvelope | undefined)?.state;
}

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
const isMyMainPhase = (state: GameState | undefined) =>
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
    const state = await savedGame(page);
    return isMyMainPhase(state) && state!.turn_number > afterTurn;
  }, { timeout: 60_000 }).toBe(true);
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
  const lands = landCount((await savedGame(page))!, PLAYER) + 1;
  const card = page.locator("[data-hand-card]").first();
  for (let attempt = 1; ; attempt += 1) {
    // Rest on the card first, as a player does. It lifts under the pointer, and without animations it does so at once:
    // the second click of a double-click that arrives together with the pointer would miss it.
    await card.hover();
    await page.waitForTimeout(400);
    await card.dblclick();
    try {
      await expect.poll(async () => landCount((await savedGame(page))!, PLAYER), { timeout: 10_000 }).toBe(lands);
      return;
    } catch (error) {
      if (attempt === 3) throw error;
      saw(`double-click ${attempt} on a hand card played no land`);
    }
  }
}

async function endTurn(page: Page): Promise<GameState> {
  const { turn_number } = (await savedGame(page))!;
  await page.getByRole("button", { name: "End turn", exact: true }).click();
  return myMainPhase(page, turn_number);
}

test("plays a land and a spell, takes the spell back, and passes three turns", async ({ page }) => {
  await openHome(page);
  await chooseDeck(page, "Dogs", DOGS);
  let state = await startSolo(page, 1);
  const turnsBefore = opponentBoards(state)[0].lands;

  await playLand(page);
  await page.getByTitle(/^Cast Isamaru, Hound of Konda/).dblclick();
  await expect.poll(async () => permanents((await savedGame(page))!, PLAYER).map(({ name }) => name).sort())
    .toEqual(["Isamaru, Hound of Konda", "Plains"]);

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

/**
 * Time every call the page makes to the engine, by kind, with its wait behind other calls, and the long tasks of the
 * page itself. `waits` are the fixed waits, in milliseconds, that are taken out, each as a range.
 */
async function timePage(page: Page, waits: [number, number][] = []) {
  await page.addInitScript((waits) => {
    const watch = window as unknown as { spent: Record<string, [number, number]> };
    watch.spent = {};
    const add = (what: string, ms: number) => {
      const entry = (watch.spent[what] ??= [0, 0]);
      entry[0] += 1;
      entry[1] += ms;
    };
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
            if (call) add(call[0], performance.now() - call[1]);
            open!.delete(data.id ?? -1);
          });
        }
        open.set(message.id, [message.type ?? "save", performance.now()]);
      }
      Reflect.apply(postMessage, this, transfer ? [message, transfer] : [message]);
    } as typeof postMessage;
    new PerformanceObserver((list) => { for (const { duration } of list.getEntries()) add("long tasks", duration); })
      .observe({ type: "longtask" });
    const { setTimeout } = window;
    window.setTimeout = ((run: TimerHandler, ms = 0, ...args: unknown[]) => {
      const out = waits.some(([from, to]) => ms >= from && ms <= to);
      if (ms >= 100 && ms <= 1000) add(`wait of ${ms >= 500 && ms <= 900 ? "500-900" : ms} ms${out ? ", taken out" : ""}`, ms);
      return setTimeout(run, out ? 0 : ms, ...args);
    }) as typeof window.setTimeout;
  }, waits);
}

/** What the page spent its time on since the last call, the most first. */
const spent = (page: Page) => page.evaluate(() => {
  const watch = window as unknown as { spent: Record<string, [number, number]> };
  const all = Object.entries(watch.spent).sort(([, a], [, b]) => b[1] - a[1]);
  watch.spent = {};
  return all.slice(0, 9).map(([what, [count, ms]]) => `${what} ${count}x ${Math.round(ms)} ms`).join("; ");
});

// Before the fix: where a round's time goes, and what is left of it without the fixed waits.
for (const [name, rounds, waits] of [
  ["as it is", 1, []],
  ["without thinking", 2, [[500, 900]]],
  ["without thinking or the auto-pass beat", 2, [[500, 900], [200, 200]]],
] as [string, number, [number, number][]][]) {
  test(`measures a round of three opponents ${name}`, async ({ page }) => {
    await timePage(page, waits);
    await openHome(page, 1);
    await page.emulateMedia({ reducedMotion: "no-preference" });
    await chooseDeck(page, "Dogs", DOGS);
    await startSolo(page, 3);
    for (let round = 1; round <= rounds; round += 1) {
      await playLand(page);
      await spent(page);
      const from = Date.now();
      await page.getByRole("button", { name: "End turn", exact: true }).click();
      const { turn_number } = (await savedGame(page))!;
      await expect.poll(async () => {
        const state = await savedGame(page);
        return isMyMainPhase(state) && state!.turn_number > turn_number;
      }, { timeout: 100_000, intervals: [100] }).toBe(true);
      saw(`round ${round}: ${((Date.now() - from) / 1000).toFixed(1)} s. ${await spent(page)}`);
    }
  });
}

test("Undo on an opponent's turn goes back to the player's last decision and stays there, with Auto-pass on", async ({ page }) => {
  await openHome(page, 1);
  await chooseDeck(page, "Dogs", DOGS);
  const decision = await startSolo(page, 3);
  await playLand(page);
  // Auto-pass ends the turn by itself, so the land was the last thing the player decided.
  await page.getByTestId("bar-mode-chip").filter({ visible: true }).click();
  await page.getByRole("menuitemradio", { name: /^Auto-pass/ }).click();
  await expect.poll(async () => (await savedGame(page))!.active_player, { intervals: [50] }).not.toBe(PLAYER);
  await undo(page).click();

  const backAtDecision = async () => {
    const state = await savedGame(page);
    return state && { turn: state.turn_number, main: isMyMainPhase(state), board: state.battlefield.length };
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
});
