// How long the solo app takes for one action on a board like that of a long game: some 70 permanents, 100 cards for
// each of four players. Each action is timed from its click until the board shows the result and takes the next click,
// with animations at their normal speed and off, and its time is split up (soloSpeedTable.ts says into what).
//
// It plays the built app with the card data the app ships with. The board is made with the app's own debug panel, and
// repeated actions start from the same board, because the app's Undo takes each one back.
//
// `pnpm test:e2e --config playwright.speed.config.ts`, with SPEED_APP for the name and SPEED_DIST for the folder of the
// app. The results go to `speed-results`; `node e2e/soloSpeedTable.ts speed-results` prints them.
/// <reference lib="dom" />
/// <reference lib="es2024.promise" />
import { mkdirSync, writeFileSync } from "node:fs";
import { cpus } from "node:os";
import { expect, test, type Locator, type Page } from "@playwright/test";
import type { GameState, TrustedGameStateEnvelope } from "../src/adapter/types.ts";
import { createCards, createTokens, field, inDebugPanel, openForm } from "./soloDebugPanel";
import { installProbe, setupCalls, timeAction, untilQuiet, type Goal } from "./soloSpeedProbe";
import { profile } from "./soloSpeedProfile";
import { measure, type Measured, type Results } from "./soloSpeedTable";

const APP = process.env.SPEED_APP ?? "app";
const PLAYER = 0;
/** After one of each kind that does not count, because the browser may still be compiling what it needs. */
const TIMES = 3;

/** Made up for this test: a green deck of creatures, mana and tokens. */
const DECK = `Commander
1 Multani, Maro-Sorcerer

Deck
40 Forest
${`Acidic Slime|Arbor Elf|Beast Whisperer|Bestial Menace|Bonesplitter|Boreal Druid|Boundless Realms
Collective Unconscious|Colossal Dreadmaw|Concordant Crossroads|Courser of Kruphix|Darksteel Ingot
Decanter of Endless Water|Elfhame Druid|Elvish Archdruid|Elvish Visionary|Enormous Baloth|Explosive Vegetation
Fyndhorn Elder|Fyndhorn Elves|Garruk Wildspeaker|Greenweaver Druid|Guardian Project|Heartbeat of Spring|Hornet Nest
Hornet Queen|Imperious Perfect|Joraga Treespeaker|Kalonian Hydra|Kodama's Reach|Lifecrafter's Bestiary
Loxodon Warhammer|Managorger Hydra|Manalith|Overrun|Priest of Titania|Primal Vigor|Primordial Hydra|Rampant Growth
Reclamation Sage|Regal Behemoth|Sakura-Tribe Elder|Shamanic Revelation|Skyshroud Claim|Sporemound|Sylvan Advocate
Terastodon|Thragtusk|Undergrowth Champion|Upwelling|Vanquisher's Banner|Vernal Bloom|Vigor|Vinelasher Kudzu
Vivien Reid|Wood Elves|Woodfall Primus|Worldspine Wurm|Yavimaya Elder`.split(/[|\n]/).map((name) => `1 ${name}`).join("\n")}`;

async function openHome(page: Page) {
  await installProbe(page);
  await page.route((url) => url.hostname !== "127.0.0.1", (route) => route.abort());
  await page.addInitScript(() => {
    if (localStorage.getItem("phase-preferences")) return;
    localStorage.setItem("phase-preferences", JSON.stringify({ version: 43, state: {
      language: "en", nativeEngineEnabled: false, telemetryEnabled: false, soloView: "classic",
      masterVolume: 0, sfxVolume: 0, musicVolume: 0, animationSpeedMultiplier: 0,
      dismissedFlowHelpNudge: true, dismissedSandboxToolsNudge: true, dismissedReportCardNudge: true,
      // The moving background and the card effects are drawn by the graphics card. The test's machine has none, and its
      // processor would spend most of its time on them.
      boardBackground: "none", vfxQuality: "minimal",
    } }));
  });
  await page.goto("/");
}

/** The engine's own record of the game, as the app last saved it. */
async function savedGame(page: Page): Promise<GameState | undefined> {
  return page.evaluate(async (id) => {
    if (!(await indexedDB.databases()).some(({ name }) => name === "phase-game-state")) return undefined;
    const { promise, resolve, reject } = Promise.withResolvers<TrustedGameStateEnvelope | undefined>();
    const open = indexedDB.open("phase-game-state");
    open.onerror = () => reject(open.error);
    open.onsuccess = () => {
      const request = open.result.transaction("phase-game-state").objectStore("phase-game-state").get(`phase-game:${id}`);
      request.onsuccess = () => resolve(request.result);
      request.onerror = () => reject(request.error);
      open.result.close();
    };
    return (await promise)?.state;
  }, new URL(page.url()).pathname.split("/").at(-1)!);
}

/** The game, once it has been saved in this state and nothing is on its way any more. */
async function gameWhere(page: Page, what: string, holds: (state: GameState) => boolean): Promise<GameState> {
  let state: GameState | undefined;
  await expect.poll(async () => {
    state = await savedGame(page);
    return state !== undefined && holds(state);
  }, { message: what, timeout: 180_000, intervals: [300] }).toBe(true);
  await untilQuiet(page);
  return state!;
}

const inMain = (state: GameState) => state.active_player === PLAYER && state.phase === "PreCombatMain"
  && state.stack.length === 0 && state.waiting_for.type === "Priority" && state.waiting_for.data.player === PLAYER;
const mine = (state: GameState) =>
  state.battlefield.map((id) => state.objects[id]).filter(({ controller }) => controller === PLAYER);
const named = (state: GameState, name: string) => mine(state).filter((object) => object.name === name);
const inHand = (state: GameState, name: string) =>
  state.players[PLAYER].hand.filter((id) => state.objects[id].name === name).at(-1)!;

async function startGame(page: Page): Promise<void> {
  await openHome(page);
  // Until the engine is compiled and has read its cards, the button is off.
  await page.getByRole("button", { name: /^Solo Practice/ }).click({ timeout: 300_000 });
  await page.getByRole("button", { name: /Import Deck/ }).first().click();
  await page.getByPlaceholder("Deck name").fill("Green creatures");
  await page.getByPlaceholder(/Paste deck list here/).fill(DECK);
  await page.getByRole("button", { name: "Import", exact: true }).click();
  await page.getByRole("radio", { name: "3", exact: true }).click();
  await page.getByRole("button", { name: /^(Start Practice|Play anyway)$/ }).click({ timeout: 120_000 });
  const keep = page.getByRole("dialog", { name: "Review your opening hand" }).getByRole("button", { name: "Keep Hand", exact: true });
  const questions = [page.getByRole("button", { name: /^(Click|Tap) to continue$/ }), page.getByRole("button", { name: /^Play First/ })];
  await expect(async () => {
    for (const answer of questions) if (await answer.isVisible()) await answer.click({ timeout: 2000 });
    await expect(keep).toBeVisible({ timeout: 500 });
  }).toPass({ timeout: 60_000 });
  await keep.click();
  await gameWhere(page, "the first main phase", inMain);
}

/**
 * What stands beside the crowd: 9 lands, a planeswalker, 12 tokens of two kinds, and an artifact that makes mana and lets the
 * player keep a full hand, so that no turn ends with a question.
 */
async function commonBoard(page: Page, panel: Locator) {
  await createCards(page, panel, "Forest", "Battlefield", 9);
  await createCards(page, panel, "Decanter of Endless Water", "Battlefield", 1);
  await createCards(page, panel, "Garruk Wildspeaker", "Battlefield", 1);
  await createTokens(panel, "Khalni Garden", /^0\/1 G Plant/, 6);
  await createTokens(panel, "Garruk Wildspeaker", /^3\/3 G Beast/, 6);
}
/** Four creatures that make mana, and the commander, whose size counts the cards in all hands. 63 cards are left in the library. */
async function elvesAndCommander(page: Page, panel: Locator) {
  await createCards(page, panel, "Fyndhorn Elves", "Battlefield", 4, true);
  await createCards(page, panel, "Multani, Maro-Sorcerer", "Battlefield", 1);
  const { library } = (await savedGame(page))!.players[PLAYER];
  await openForm(panel, "Player", /^Mill\s*[+−]$/);
  await field(panel, "Count").getByRole("spinbutton").fill(String(library.length - 63));
  await panel.getByRole("button", { name: "Mill", exact: true }).click();
  await expect(panel.getByText("Mill applied", { exact: true })).toBeVisible({ timeout: 120_000 });
}

/** Tap creatures one by one, by the debug menu of each: the untapped top card of their pile goes to the tapped one. */
async function tapCreatures(page: Page, name: string, count: number) {
  await page.keyboard.press("k");
  for (let tapped = 0; tapped < count; tapped += 1) {
    const state = await gameWhere(page, `${tapped} tapped`, (now) => named(now, name).filter((object) => object.tapped).length === tapped);
    const untapped = named(state, name).filter((object) => !object.tapped).map(({ id }) => `[data-permanent-card="${id}"]`);
    await page.locator(untapped.join(",")).first().click();
    await page.getByRole("menuitem", { name: "Tap", exact: true }).click();
  }
  await gameWhere(page, `${count} tapped`, (now) => named(now, name).filter((object) => object.tapped).length === count);
  await page.keyboard.press("k");
}

/** The board on screen. */
let view: Measured["view"] = "classic";
let speed = 0;
/** The speed of animations, by the slider in the app's settings. The page stays, as in a long game. */
async function setSpeed(page: Page, multiplier: 0 | 1) {
  speed = multiplier;
  await page.getByRole("button", { name: "Game menu", exact: true }).click();
  await page.getByRole("button", { name: "Settings", exact: true }).click();
  await page.getByRole("button", { name: "Pacing", exact: true }).click();
  // To the right is faster, and all the way to the right is off.
  const slider = page.getByRole("slider", { name: "Animation Speed", exact: true });
  await slider.fill(String(2 - multiplier));
  await page.keyboard.press("Escape");
  await expect(slider).toBeHidden();
  expect(await page.evaluate(() => JSON.parse(localStorage.getItem("phase-preferences")!).state.animationSpeedMultiplier)).toBe(multiplier);
  await untilQuiet(page);
}
async function reload(page: Page) {
  await page.reload();
  await expect(page.getByTestId("player-area-0")).toBeVisible({ timeout: 120_000 });
  await expect(page.getByRole("button", { name: "End turn", exact: true })).toBeEnabled({ timeout: 120_000 });
  await gameWhere(page, "the continued game", inMain);
}

let measured: Measured[] = [];
let setup: Results["setup"] = {};
const problems: string[] = [];

function writeResults(title: string) {
  mkdirSync("speed-results", { recursive: true });
  const { model } = cpus()[0];
  const results: Results = { app: `${APP}: ${title}`, machine: `${cpus().length} x ${model.trim()}`, setup, measured };
  writeFileSync(`speed-results/${title.replaceAll(" ", "-")}-${APP}.json`, JSON.stringify(results));
}

type Timer = (goal: Goal, act: () => Promise<void>, event?: "click" | "dblclick", limit?: number) => Promise<void>;

/** Time one kind of action several times over. `run` brings the board to it, times it once, and takes it back. */
async function repeat(page: Page, action: string, run: (time: Timer) => Promise<void>, times = TIMES) {
  const where = view === "table" ? "table view" : `animations ${speed ? "on" : "off"}`;
  await test.step(`${action} (${where})`, async () => {
    try {
      for (let round = 0; round <= times; round += 1) {
        await run(async (goal, act, event, limit) => {
          const permanents = (await savedGame(page))!.battlefield.length;
          const span = await timeAction(page, goal, act, event, limit);
          measured.push(measure(span, { action, speed, view, warmUp: times > 0 && round === 0, permanents }));
          writeResults(test.info().title);
        });
      }
    } catch (error) {
      // The other actions are still worth timing. The test fails at its end.
      problems.push(`${action} (${where}): ${error instanceof Error ? error.message : String(error)}`);
      await page.screenshot({ path: test.info().outputPath(`${action}-${where}.png`) });
      await reload(page);
    }
  });
}

/** Undo, until the saved game is as it was before. */
async function takeBack(page: Page, what: string, holds: (state: GameState) => boolean) {
  await page.locator("[data-undo-button]").click();
  await gameWhere(page, what, holds);
}

/** Rest on a card of the hand, and give the gesture that plays it: a double-click, and in the table view a click. */
async function playFromHand(page: Page, id: number): Promise<[act: () => Promise<void>, event: "click" | "dblclick"]> {
  if (view === "table") {
    const card = page.locator(`[data-player-hand] [data-object-id="${id}"] > button`);
    await card.hover();
    await page.waitForTimeout(500);
    return [() => card.click(), "click"];
  }
  const card = page.locator(`[data-hand-card][data-object-id="${id}"]`);
  // In a full hand the next card lies over the middle of this one.
  const { width, height } = (await card.boundingBox())!;
  const position = { x: width * 0.2, y: height / 2 };
  // Rest on the card first, as a player does: it lifts under the pointer.
  await card.hover({ position });
  await page.waitForTimeout(500);
  return [() => card.dblclick({ position }), "dblclick"];
}

/** A button of the corner panel. It drops a press while its words are still changing, which a player waits out. */
async function corner(page: Page, name: string | RegExp): Promise<Locator> {
  const button = page.getByRole("button", { name, exact: true });
  await expect(button).toBeEnabled();
  await page.waitForTimeout(800);
  return button;
}

// In the table view the pass that leads to an attack is called "Attack", and the one that leads to the next turn "End turn".
const NEXT_MAIN: Goal = { kind: "button", says: "(^Attack|Go to (Combat|Attackers))$" };
const SECOND_MAIN: Goal = { kind: "button", says: "(^End turn|Go to (End Step|Next Turn))$" };

async function tapLands(page: Page) {
  let taps = 0;
  await repeat(page, "tap a land for mana", async (time) => {
    const state = (await savedGame(page))!;
    const attribute = view === "table" ? "data-object-id" : "data-permanent-card";
    const forest = named(state, "Forest").filter(({ tapped }) => !tapped).map(({ id }) => `[${attribute}="${id}"]`);
    const card = page.locator(forest.join(",")).first();
    const id = Number(await card.getAttribute(attribute));
    await time({ kind: "tapped", id }, () => card.click());
    taps += 1;
  });
  // A problem on the way reloads the page, and a reloaded page has nothing to take back.
  for (; taps > 0 && await page.locator("[data-undo-button]").isVisible(); taps -= 1) {
    await takeBack(page, "an untapped land", (now) => inMain(now) && named(now, "Forest").filter(({ tapped }) => tapped).length === taps - 1);
  }
}

async function castCreature(page: Page) {
  await repeat(page, "cast a creature", async (time) => {
    const id = inHand((await savedGame(page))!, "Grizzly Bears");
    await time({ kind: "onBattlefield", id }, ...await playFromHand(page, id));
    await takeBack(page, "the creature in the hand", (now) => inMain(now) && now.players[PLAYER].hand.includes(id));
  });
}

async function playLand(page: Page, action: string, tokens: number, times = TIMES) {
  await repeat(page, action, async (time) => {
    const id = inHand((await savedGame(page))!, "Forest");
    await time({ kind: "gained", count: 1 + tokens }, ...await playFromHand(page, id), tokens > 6 ? 900_000 : undefined);
    if (times > 0) await takeBack(page, "the land in the hand", (now) => inMain(now) && now.players[PLAYER].hand.includes(id));
  }, times);
}

/** All 18 against one opponent. The button that sends them is still to be pressed. */
async function declareOnClassicBoard(page: Page): Promise<Locator> {
  await (await corner(page, "Attack with All")).click();
  await (await corner(page, "Confirm Attackers (18)")).click();
  return page.getByRole("dialog", { name: "Choose Attack Target" }).getByRole("button", { name: /^Attack .+ with 18 creatures$/ }).first();
}
async function declareInTable(page: Page): Promise<Locator> {
  await (await corner(page, "Attack with everything")).click();
  await expect(page.getByRole("heading", { name: /^18 attackers,/ })).toBeVisible();
  return corner(page, "Confirm attack");
}

async function attack(page: Page) {
  await (await corner(page, view === "table" ? "Attack" : /^Go to (Combat|Attackers)/)).click();
  const declaring = (state: GameState) => state.waiting_for.type === "DeclareAttackers";
  await gameWhere(page, "the declaration of attackers", declaring);
  await repeat(page, "declare 18 attackers", async (time) => {
    const confirm = await (view === "table" ? declareInTable(page) : declareOnClassicBoard(page));
    await time(SECOND_MAIN, () => confirm.click());
    await takeBack(page, "the declaration of attackers", declaring);
  });
  if (declaring((await savedGame(page))!)) await takeBack(page, "the main phase before combat", inMain);
}

/** Each time from the same turn, since the opponents have more permanents after it. */
async function passTurns(page: Page) {
  await repeat(page, "pass the turn", async (time) => {
    const { turn_number } = (await savedGame(page))!;
    const endTurn = await corner(page, "End turn");
    await time(NEXT_MAIN, () => endTurn.click());
    await gameWhere(page, "the next main phase", (now) => inMain(now) && now.turn_number > turn_number);
    await takeBack(page, "the turn that was passed", (now) => inMain(now) && now.turn_number === turn_number);
  });
}

// playwright.config.ts takes every spec in this folder, and its app is built without card data.
test.skip(!process.env.SPEED_APP, "Times a finished solo app: SPEED_APP names it, with playwright.speed.config.ts.");

const pageErrors: string[] = [];
test.beforeEach(({ page }) => {
  measured = [];
  setup = {};
  view = "classic";
  pageErrors.length = 0;
  problems.length = 0;
  page.on("pageerror", (error) => pageErrors.push(error.message));
});
test.afterEach(async ({ page }) => {
  if (test.info().status === test.info().expectedStatus) return;
  const state = await savedGame(page).catch(() => undefined);
  const game = state && {
    turn: state.turn_number, active: state.active_player, phase: state.phase, waitingFor: state.waiting_for.type,
    stack: state.stack.length, permanents: mine(state).length, hand: state.players[PLAYER].hand.map((id) => state.objects[id].name),
  };
  await test.info().attach("game", { body: JSON.stringify({ problems, errors: pageErrors.slice(-5), game }), contentType: "application/json" });
});

/** What loading takes, in the page as it was opened last. */
async function keepSetup(page: Page) {
  for (const { type, started, done } of await setupCalls(page)) setup[type] ??= done - started;
}

/** A creature with landfall, which makes a token for each land. */
const LANDFALL = "Sporemound";

/** The board of a long game, after a turn in which most of the crowd was tapped. */
async function longGame(page: Page, crowd = LANDFALL) {
  await startGame(page);
  await keepSetup(page);
  await inDebugPanel(page, async (panel) => {
    await commonBoard(page, panel);
    await createCards(page, panel, crowd, "Battlefield", 34, true);
  });
  await (await corner(page, "End turn")).click();
  await gameWhere(page, "the second turn", (now) => inMain(now) && now.players[PLAYER].turns_taken === 2);
  // What came last turn can attack: the 6 Plants, the 6 Beasts and 6 of the crowd. The other 28 are tapped. Together the 18
  // deal less than 40 damage, so that an attack on one opponent doesn't end the game for them.
  await tapCreatures(page, crowd, 28);
  await inDebugPanel(page, async (panel) => {
    await elvesAndCommander(page, panel);
    await createCards(page, panel, "Grizzly Bears", "Hand", 1);
  });
}

test("a long game", async ({ page }) => {
  await longGame(page);
  for (const multiplier of [1, 0] as const) {
    await setSpeed(page, multiplier);
    await page.screenshot({ path: test.info().outputPath(`board-${multiplier}.png`) });
    await tapLands(page);
    await castCreature(page);
    await attack(page);
  }
  await keepSetup(page);
  for (const multiplier of [0, 1] as const) {
    await setSpeed(page, multiplier);
    await passTurns(page);
  }
  // Each of the crowd makes a token. Only once: the board is another one after it.
  await inDebugPanel(page, (panel) => createCards(page, panel, "Forest", "Hand", 1));
  await playLand(page, "play a land with 34 landfall creatures", 34, 0);
  expect(problems).toEqual([]);
});

test("a land drop", async ({ page }) => {
  await startGame(page);
  await keepSetup(page);
  await inDebugPanel(page, async (panel) => {
    await commonBoard(page, panel);
    // As many creatures as in the long game, but none with landfall.
    await createCards(page, panel, "Grizzly Bears", "Battlefield", 34, true);
    await elvesAndCommander(page, panel);
    await createCards(page, panel, "Forest", "Hand", 1);
  });
  for (const multiplier of [1, 0] as const) {
    await setSpeed(page, multiplier);
    await playLand(page, "play a land, no landfall", 0);
  }
  await inDebugPanel(page, (panel) => createCards(page, panel, LANDFALL, "Battlefield", 6, true));
  for (const multiplier of [0, 1] as const) {
    if (multiplier !== speed) await setSpeed(page, multiplier);
    await playLand(page, "play a land with 6 landfall creatures", 6);
  }
  expect(problems).toEqual([]);
});

/** Cards that stand alone in their piles. None does anything by itself, or can do anything at an instant's speed: the game would stop for it. */
const ONE_OF_A_KIND = [
  "Boreal Druid", "Fyndhorn Elder", "Greenweaver Druid", "Priest of Titania", "Elvish Archdruid", "Elvish Warrior", "Norwood Ranger",
  "Worldspine Wurm", "Centaur Courser", "Trained Armodon", "Alpine Grizzly", "Kalonian Tusker", "Darksteel Ingot", "Manalith",
];

/** The other board, by the Solo menu, as a player changes it in the middle of a game. */
async function showView(page: Page, next: Measured["view"]) {
  if (view !== next) {
    await page.getByRole("button", { name: "Solo", exact: true }).filter({ visible: true }).click();
    await page.getByRole("menuitem", { name: next === "table" ? "Table view" : "Classic board", exact: true }).click();
    view = next;
  }
  await expect(page.getByTestId("table-view")).toHaveCount(next === "table" ? 1 : 0);
  await untilQuiet(page);
}

test("the table view against the classic board", async ({ page }) => {
  // Creatures without landfall, so that playing a land is one step. All the actions start from this one board.
  await longGame(page, "Runeclaw Bear");
  await inDebugPanel(page, async (panel) => {
    for (const name of ONE_OF_A_KIND) await createCards(page, panel, name, "Battlefield", 1);
    await createCards(page, panel, "Forest", "Hand", 1);
  });
  await keepSetup(page);
  for (const next of ["classic", "table"] as const) {
    await showView(page, next);
    await page.screenshot({ path: test.info().outputPath(`board-${next}.png`) });
    await tapLands(page);
    await castCreature(page);
    await playLand(page, "play a land", 0);
    await attack(page);
  }
  for (const next of ["table", "classic"] as const) {
    await showView(page, next);
    await passTurns(page);
  }
  expect(problems).toEqual([]);
});

test("a profile", async ({ page, browser }) => {
  test.skip(!process.env.SPEED_PROFILE, "Tells something only of a build that keeps its functions' names.");
  await longGame(page);
  // The page and the engine are compiled again, for speed, when they have run for a while.
  await castCreature(page);

  const under = async (name: string, act: () => Promise<unknown>) => {
    const lines = await profile(browser, page, name, act);
    mkdirSync("speed-results", { recursive: true });
    writeFileSync(`speed-results/profile-${name.replaceAll(" ", "-")}-${APP}.txt`, lines.join("\n"));
  };
  const forests = named((await savedGame(page))!, "Forest").map(({ id }) => id);
  await under("tap lands", async () => {
    for (const _ of forests.slice(0, 3)) {
      const untapped = page.locator(forests.map((id) => `[data-permanent-card="${id}"]:not([data-tap-angle])`).join(",")).first();
      await timeAction(page, { kind: "tapped", id: Number(await untapped.getAttribute("data-permanent-card")) }, () => untapped.click());
    }
  });
  const bears = inHand((await savedGame(page))!, "Grizzly Bears");
  const cast = await playFromHand(page, bears);
  await under("cast a creature", () => timeAction(page, { kind: "onBattlefield", id: bears }, ...cast));
  const endTurn = await corner(page, "End turn");
  await under("pass the turn", () => timeAction(page, NEXT_MAIN, () => endTurn.click()));
});
