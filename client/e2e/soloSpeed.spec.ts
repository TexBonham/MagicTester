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
import { installProbe, setupCalls, timeAction, untilQuiet, type Goal } from "./soloSpeedProbe";
import { profile } from "./soloSpeedProfile";
import { measure, type Measured, type Results } from "./soloSpeedTable";

const APP = process.env.SPEED_APP ?? "app";
const PLAYER = 0;
/** After one of each kind that does not count, because the browser may still be compiling what it needs. */
const TIMES = 3;

const DECK = `Commander
1 Omnath, Locus of Mana

Deck
40 Forest
${`Scute Swarm|Avenger of Zendikar|Doubling Cube|Freyalise, Llanowar's Fury|Llanowar Elves|Elvish Mystic|Fyndhorn Elves
Priest of Titania|Elvish Archdruid|Joraga Treespeaker|Arbor Elf|Sol Ring|Worldspine Wurm|Craterhoof Behemoth
Rampaging Baloths|Vigor|Oracle of Mul Daya|Azusa, Lost but Seeking|Courser of Kruphix|Eternal Witness|Reclamation Sage
Acidic Slime|Terastodon|Woodfall Primus|Vorinclex, Voice of Hunger|Kalonian Hydra|Managorger Hydra|Genesis Wave|Cultivate
Kodama's Reach|Rampant Growth|Farseek|Explosive Vegetation|Skyshroud Claim|Boundless Realms|Harmonize|Rishkar's Expertise
Shamanic Revelation|Garruk Wildspeaker|Garruk, Primal Hunter|Nissa, Who Shakes the World|Burgeoning|Exploration
Lifecrafter's Bestiary|Zendikar Resurgent|Mana Reflection|Lightning Greaves|Swiftfoot Boots|The Great Henge
Vanquisher's Banner|Beast Whisperer|Guardian Project|Yavimaya Elder|Sakura-Tribe Elder|Wood Elves|Solemn Simulacrum
Hornet Queen|Thragtusk|Reliquary Tower`.split(/[|\n]/).map((name) => `1 ${name}`).join("\n")}`;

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
  await page.getByPlaceholder("Deck name").fill("Omnath");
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

// The app's own debug panel, which any game against the computer offers.

async function inDebugPanel(page: Page, fill: (panel: Locator) => Promise<void>) {
  await page.keyboard.press("Backquote");
  const panel = page.locator("div.fixed").filter({ has: page.getByText("Debug Panel", { exact: true }) }).last();
  await panel.getByRole("button", { name: "actions", exact: true }).click();
  await fill(panel);
  await panel.getByRole("button", { name: "×", exact: true }).click();
  await expect(panel).toBeHidden();
  await untilQuiet(page);
}
const field = (panel: Locator, label: string) =>
  panel.locator("label").filter({ hasText: new RegExp(`^${label}$`) }).locator("xpath=..");

async function openForm(panel: Locator, tab: string, form: RegExp) {
  await panel.getByRole("button", { name: tab, exact: true }).click();
  const header = panel.getByRole("button", { name: form });
  if ((await header.textContent())!.endsWith("+")) await header.click();
}

async function createCards(page: Page, panel: Locator, name: string, zone: "Hand" | "Battlefield", count: number, asToken = false) {
  await openForm(panel, "Create", /^Create Card\s*[+−]$/);
  await field(panel, "Card Name").getByRole("textbox").fill(name);
  const zones = field(panel, "Zone").getByRole("button");
  if ((await zones.textContent())!.trim() !== zone) {
    await zones.click();
    await page.getByRole("option", { name: zone, exact: true }).click();
  }
  await field(panel, "Copies").getByRole("spinbutton").fill(String(count));
  if (zone === "Battlefield") await panel.getByRole("checkbox", { name: "Create as token" }).setChecked(asToken);
  await panel.getByRole("button", { name: "Create Card", exact: true }).click();
  await expect(panel.getByText("CreateCard applied", { exact: true })).toBeVisible({ timeout: 120_000 });
}

async function createTokens(panel: Locator, source: string, body: RegExp, count: number) {
  await openForm(panel, "Create", /^Create Token \(Catalog\)\s*[+−]$/);
  await field(panel, "Search").getByRole("textbox").fill(source);
  await panel.getByRole("button", { name: body }).first().click();
  await field(panel, "Copies").getByRole("spinbutton").fill(String(count));
  await panel.getByRole("button", { name: "Create Selected Token", exact: true }).click();
  await expect(panel.getByText("CreateToken applied", { exact: true })).toBeVisible({ timeout: 120_000 });
}

/** What the player had beside the Scute Swarms: 6 Plants, 6 Wurms, Doubling Cube, Freyalise and 9 lands, one of which keeps his hand. */
async function commonBoard(page: Page, panel: Locator) {
  await createCards(page, panel, "Forest", "Battlefield", 8);
  await createCards(page, panel, "Reliquary Tower", "Battlefield", 1);
  await createCards(page, panel, "Doubling Cube", "Battlefield", 1);
  await createCards(page, panel, "Freyalise, Llanowar's Fury", "Battlefield", 1);
  await createTokens(panel, "Avenger of Zendikar", /^0\/1 G Plant/, 6);
  await createTokens(panel, "Sandwurm Convergence", /^5\/5 G Wurm/, 6);
}
/** The four Elf Druids, as the same card, and the commander. 63 cards are left in the library. */
async function elvesAndOmnath(page: Page, panel: Locator) {
  await createCards(page, panel, "Llanowar Elves", "Battlefield", 4, true);
  await createCards(page, panel, "Omnath, Locus of Mana", "Battlefield", 1);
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

let speed = 0;
/** The speed of animations, by the slider in the app's settings. The page stays, as the player's does through a long game. */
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
  await test.step(`${action} (animations ${speed ? "on" : "off"})`, async () => {
    try {
      for (let round = 0; round <= times; round += 1) {
        await run(async (goal, act, event, limit) => {
          const permanents = (await savedGame(page))!.battlefield.length;
          const span = await timeAction(page, goal, act, event, limit);
          measured.push(measure(span, { action, speed, warmUp: times > 0 && round === 0, permanents }));
          writeResults(test.info().title);
        });
      }
    } catch (error) {
      // The other actions are still worth timing. The test fails at its end.
      problems.push(`${action} (animations ${speed ? "on" : "off"}): ${error instanceof Error ? error.message : String(error)}`);
      await page.screenshot({ path: test.info().outputPath(`${action}-${speed}.png`) });
      await reload(page);
    }
  });
}

/** Undo, until the saved game is as it was before. */
async function takeBack(page: Page, what: string, holds: (state: GameState) => boolean) {
  await page.locator("[data-undo-button]").click();
  await gameWhere(page, what, holds);
}

async function playFromHand(page: Page, id: number) {
  const card = page.locator(`[data-hand-card][data-object-id="${id}"]`);
  // Rest on the card first, as a player does: it lifts under the pointer.
  await card.hover();
  await page.waitForTimeout(500);
  return () => card.dblclick();
}

/** A button of the corner panel. It drops a press while its words are still changing, which a player waits out. */
async function corner(page: Page, name: string | RegExp): Promise<Locator> {
  const button = page.getByRole("button", { name, exact: true });
  await expect(button).toBeEnabled();
  await page.waitForTimeout(800);
  return button;
}

const NEXT_MAIN: Goal = { kind: "button", says: "Go to (Combat|Attackers)$" };
const SECOND_MAIN: Goal = { kind: "button", says: "Go to (End Step|Next Turn)$" };

async function tapLands(page: Page) {
  let taps = 0;
  await repeat(page, "tap a land for mana", async (time) => {
    const state = (await savedGame(page))!;
    const forest = named(state, "Forest").filter(({ tapped }) => !tapped).map(({ id }) => `[data-permanent-card="${id}"]`);
    const card = page.locator(forest.join(",")).first();
    const id = Number(await card.getAttribute("data-permanent-card"));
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
    await time({ kind: "onBattlefield", id }, await playFromHand(page, id), "dblclick");
    await takeBack(page, "the creature in the hand", (now) => inMain(now) && now.players[PLAYER].hand.includes(id));
  });
}

async function playLand(page: Page, action: string, tokens: number, times = TIMES) {
  await repeat(page, action, async (time) => {
    const id = inHand((await savedGame(page))!, "Forest");
    await time({ kind: "gained", count: 1 + tokens }, await playFromHand(page, id), "dblclick", tokens > 6 ? 900_000 : undefined);
    if (times > 0) await takeBack(page, "the land in the hand", (now) => inMain(now) && now.players[PLAYER].hand.includes(id));
  }, times);
}

async function attack(page: Page) {
  await (await corner(page, /^Go to (Combat|Attackers)/)).click();
  const declaring = (state: GameState) => state.waiting_for.type === "DeclareAttackers";
  await gameWhere(page, "the declaration of attackers", declaring);
  await repeat(page, "declare 18 attackers", async (time) => {
    await (await corner(page, "Attack with All")).click();
    await (await corner(page, "Confirm Attackers (18)")).click();
    const target = page.getByRole("dialog", { name: "Choose Attack Target" }).getByRole("button", { name: /^Attack .+ with 18 creatures$/ }).first();
    await time(SECOND_MAIN, () => target.click());
    await takeBack(page, "the declaration of attackers", declaring);
  });
  if (declaring((await savedGame(page))!)) await takeBack(page, "the main phase before combat", inMain);
}

async function passTurns(page: Page) {
  await repeat(page, "pass the turn", async (time) => {
    const endTurn = await corner(page, "End turn");
    await time(NEXT_MAIN, () => endTurn.click());
    await gameWhere(page, "the next main phase", inMain);
  });
}

// playwright.config.ts takes every spec in this folder, and its app is built without card data.
test.skip(!process.env.SPEED_APP, "Times a finished solo app: SPEED_APP names it, with playwright.speed.config.ts.");

const pageErrors: string[] = [];
test.beforeEach(({ page }) => {
  measured = [];
  setup = {};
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

/** The player's board, after a turn in which most of his Scute Swarms were tapped. */
async function longGame(page: Page) {
  await startGame(page);
  await keepSetup(page);
  await inDebugPanel(page, async (panel) => {
    await commonBoard(page, panel);
    await createCards(page, panel, "Scute Swarm", "Battlefield", 34, true);
  });
  await (await corner(page, "End turn")).click();
  await gameWhere(page, "the second turn", (now) => inMain(now) && now.players[PLAYER].turns_taken === 2);
  // What came last turn can attack: the 6 Plants, the 6 Wurms and 6 of the Scute Swarms. The other 28 are tapped.
  await tapCreatures(page, "Scute Swarm", 28);
  await inDebugPanel(page, async (panel) => {
    await elvesAndOmnath(page, panel);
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
  // Every Scute Swarm makes another one, as in the player's own game. Only once: the board is another one after it.
  await inDebugPanel(page, (panel) => createCards(page, panel, "Forest", "Hand", 1));
  await playLand(page, "play a land with 34 Scute Swarms", 34, 0);
  expect(problems).toEqual([]);
});

test("a land drop", async ({ page }) => {
  await startGame(page);
  await keepSetup(page);
  await inDebugPanel(page, async (panel) => {
    await commonBoard(page, panel);
    // As many creatures as in the long game, but none with landfall.
    await createCards(page, panel, "Grizzly Bears", "Battlefield", 34, true);
    await elvesAndOmnath(page, panel);
    await createCards(page, panel, "Forest", "Hand", 1);
  });
  for (const multiplier of [1, 0] as const) {
    await setSpeed(page, multiplier);
    await playLand(page, "play a land, no landfall", 0);
  }
  await inDebugPanel(page, (panel) => createCards(page, panel, "Scute Swarm", "Battlefield", 6, true));
  for (const multiplier of [0, 1] as const) {
    if (multiplier !== speed) await setSpeed(page, multiplier);
    await playLand(page, "play a land with 6 Scute Swarms", 6);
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
  await under("cast a creature", () => timeAction(page, { kind: "onBattlefield", id: bears }, cast, "dblclick"));
  const endTurn = await corner(page, "End turn");
  await under("pass the turn", () => timeAction(page, NEXT_MAIN, () => endTurn.click()));
});
