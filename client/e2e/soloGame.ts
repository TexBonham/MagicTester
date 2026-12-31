// What the browser games of solo practice share: a game is started through the screens a player uses, on the real WASM
// engine, and read from the app's own save. The gestures work on the board that is on screen: the table view, which is
// what the app shows by itself, or the classic board.
/// <reference lib="dom" />
/// <reference lib="es2024.promise" />
import { readFileSync } from "node:fs";
import { expect, test, type Locator, type Page } from "@playwright/test";
import type { GameState, PhaseStop, TrustedGameStateEnvelope } from "../src/adapter/types.ts";
import { visibleHandCardPoint } from "./handCardClick.ts";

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
export const CARD_DATA = /\/card-data(-[0-9a-f]{16})?\.json$/;

/** As in the app's preferences, whose module needs the whole app. */
export type SoloView = "table" | "classic";
/** The seat of the player. */
export const PLAYER = 0;

export interface HomeOptions {
  /** The table is the app's own choice, so only the other one is written into its settings. */
  view?: SoloView;
  /** Of the classic board. 1 is what a player starts with, 0 is off. The table view has no animations. */
  animationSpeedMultiplier?: number;
  phaseStops?: PhaseStop[];
  /** Who taps for a spell: the app, as a player finds it, or the player. */
  spellPaymentMode?: "auto" | "manual";
}

export async function openHome(
  page: Page, { view = "table", animationSpeedMultiplier = 0, phaseStops = [], spellPaymentMode = "auto" }: HomeOptions = {},
) {
  await page.route((url) => url.hostname !== "127.0.0.1" && url.hostname !== "localhost", (route) => route.abort());
  await page.route("**/scryfall-data.json", (route) => route.fulfill({ json: {} }));
  await page.route("**/scryfall-sets.json", (route) => route.fulfill({ json: {} }));
  if (!process.env.SOLO_APP_CARDS) {
    const cards = cardDatabase();
    await page.route(CARD_DATA, (route) => route.fulfill({ json: cards }));
  }
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.addInitScript((chosen) => {
    // Take the plain download, as a browser without a "save as" window does.
    Object.defineProperty(window, "showSaveFilePicker", { value: undefined });
    if (localStorage.getItem("phase-preferences")) return;
    localStorage.setItem("phase-preferences", JSON.stringify({ version: 43, state: {
      language: "en", nativeEngineEnabled: false, ...chosen, masterVolume: 0, sfxVolume: 0, musicVolume: 0,
    } }));
  }, { animationSpeedMultiplier, phaseStops, spellPaymentMode, ...(view === "classic" && { soloView: view }) });
  await page.goto("/");
}

export async function chooseDeck(page: Page, name: string, list: string) {
  await page.getByRole("button", { name: /^Solo Practice/ }).click();
  await importDeck(page, name, list);
}

/** Bring a deck in on a page that starts games with one. It is then the chosen one. */
export async function importDeck(page: Page, name: string, list: string) {
  await page.getByRole("button", { name: /Import Deck/ }).first().click();
  await page.getByPlaceholder("Deck name").fill(name);
  await page.getByPlaceholder(/Paste deck list here/).fill(list);
  await page.getByRole("button", { name: "Import", exact: true }).click();
  // Earlier runs of the bot with this deck have its name as a heading too, without a title.
  await expect(page.getByRole("heading", { name, exact: true }).and(page.getByTitle(name, { exact: true }))).toBeVisible();
}

/** Add an event on the setup page. The app fills in the card for what happens. */
export async function addEvent(page: Page, whatHappens: string, afterTurn: number) {
  await page.getByRole("button", { name: "Add event", exact: true }).click();
  const row = page.getByRole("list", { name: "Events (optional)" }).getByRole("listitem").last();
  await row.getByRole("button", { name: "What happens" }).click();
  await page.getByRole("option", { name: whatHappens, exact: true }).click();
  // What happens decides which turns the field takes.
  await row.getByRole("spinbutton", { name: "After my turn" }).fill(String(afterTurn));
}

export const gameId = (page: Page) => new URL(page.url()).pathname.split("/").at(-1)!;

/** The turns of three opponents come before the player's next one, on a runner that draws without a graphics card. */
export const MY_TURN = 180_000;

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

export const savedGame = (page: Page, id = gameId(page)) => readSave(page, id) as Promise<GameState | undefined>;

/** What to wait for in the game on screen. */
export type Moment = Pick<GameState, "turn_number" | "active_player" | "phase" | "waiting_for"> & {
  permanents: number;
  /** The names of the cards on the stack. */
  stack: string[];
  /** How far each scheduled event has come, in the order of the list. */
  events: string[];
};
export const moment = (page: Page) => readSave(page, gameId(page), "moment") as Promise<Moment | undefined>;

export const opponentIds = (state: GameState) => state.players.map(({ id }) => id).filter((id) => id !== PLAYER);
export const permanents = (state: GameState, controller: number) =>
  state.battlefield.map((id) => state.objects[id]).filter((object) => object.controller === controller);
export const landCount = (state: GameState, controller: number) =>
  permanents(state, controller).filter((object) => object.card_types.core_types.includes("Land")).length;
/** What each opponent has on the battlefield: lands, and anything else. */
export const opponentBoards = (state: GameState) => opponentIds(state).map((id) => {
  const lands = landCount(state, id);
  return { lands, others: permanents(state, id).length - lands };
});

/** The names of the cards the player brought: the deck this game was dealt. */
export const deck = (state: GameState) =>
  Object.values(state.objects).filter(({ owner }) => owner === PLAYER).map(({ name }) => name).sort();

/** What is no fault but worth knowing: it goes into the run's summary. */
export const saw = (text: string) => test.info().annotations.push({ type: "saw", description: text });

/** The table has Undo beside Resolve while something can resolve, and else among its small buttons. */
export const undo = (page: Page) => page.locator('[data-undo-button], [data-corner-press="undo"]');
export const isMyMainPhase = (state: Moment | undefined) =>
  state?.active_player === PLAYER && state.phase === "PreCombatMain"
  && state.waiting_for.type === "Priority" && state.waiting_for.data.player === PLAYER;

export const pageErrors: string[] = [];

/** For a failed test, what the game was doing: the page's own errors, and the game as last saved. Called once by a spec. */
export function reportFailedGames(): void {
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
}

/**
 * Go through what the game shows before the opening hand, and give the hand's panel. Who begins is random: the roll
 * waits for a click (it is left out when animations are off), and a player who wins it is asked who takes the first turn.
 */
export async function openingHand(page: Page): Promise<Locator> {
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

export async function keepHand(page: Page) {
  await (await openingHand(page)).getByRole("button", { name: "Keep Hand", exact: true }).click();
}

/** Wait for the player's own main phase, in the saved game and on the board, and give the saved game there. */
export async function myMainPhase(page: Page, afterTurn = 0): Promise<GameState> {
  await expect.poll(async () => {
    const now = await moment(page);
    return isMyMainPhase(now) && now!.turn_number > afterTurn;
  }, { timeout: MY_TURN, intervals: [500] }).toBe(true);
  // A continued game was saved in this phase before the page has loaded it.
  await expect(page.getByRole("button", { name: "End turn", exact: true })).toBeEnabled({ timeout: 60_000 });
  return (await savedGame(page))!;
}

export async function startSolo(page: Page, opponents: 1 | 2 | 3, start = "Start Practice"): Promise<GameState> {
  await page.getByRole("radio", { name: String(opponents), exact: true }).click();
  await page.getByRole("button", { name: start, exact: true }).click({ timeout: 60_000 });
  await keepHand(page);
  return myMainPhase(page);
}

/** The board that is on screen is the one that the player has chosen, or that the app shows by itself. */
export async function expectView(page: Page, view: SoloView) {
  await expect(page.getByTestId("table-view")).toHaveCount(view === "table" ? 1 : 0);
  await expect(page.locator("[data-board-grid]")).toHaveCount(view === "table" ? 0 : 1);
}

/** The spell on the stack, as the board shows it. */
export const onStack = (page: Page, card: string) =>
  page.locator("[data-stack-entry]").and(page.getByRole("group", { name: card, exact: true }))
    .or(tablePart(page, "Stack").locator("[data-stack-entry]").filter({ hasText: card }));

/** The table view is on screen, and not the classic board. */
export const onTable = (page: Page) => page.getByTestId("table-view").isVisible();

/** The table view's part with this name: "Your hand", "Your decision". */
export const tablePart = (page: Page, name: string) => page.getByTestId("table-view").getByRole("region", { name, exact: true });

/** This text, as a part of a regular expression. */
export const literally = (text: string) => text.replaceAll(/[.*+?^${}()|[\]\\]/g, "\\$&");

/** The cards of the table view's hand that can be played now and whose name and marks begin like this: "Forest, Land". */
export const playable = (page: Page, start: string) =>
  tablePart(page, "Your hand").getByRole("button", { name: new RegExp(`^${literally(start)}\\b(?!.*, Can't be played now$)`) });

/**
 * Rest on a hand card of the classic board as a player does, and give the place of the pointer for a double-click. In a full
 * hand the next card lies over the middle of this one, and the player's bar over its lower half: the pointer goes where the
 * card shows. There it lifts, upright and over the others, and without animations it does so at once: the second click of
 * a double-click that arrives together with the pointer would miss it.
 */
export async function restOnHandCard(page: Page, card: Locator, ms = 400): Promise<{ x: number; y: number }> {
  let place = { x: 0, y: 0 };
  for (const wait of [ms, 0]) {
    place = await visibleHandCardPoint(card, [0.5, 0.4, 0.3, 0.2, 0.1]);
    await page.mouse.move(place.x, place.y);
    await page.waitForTimeout(wait);
  }
  return place;
}

/**
 * Play a land, in a game whose hand holds nothing else. On every turn, too: a player who never plays one has a card to
 * discard at the end of the turn.
 */
export async function playLand(page: Page) {
  const played = (await moment(page))!.permanents + 1;
  const landed = (timeout: number) => expect.poll(async () => (await moment(page))!.permanents, { timeout }).toBe(played);
  if (await onTable(page)) {
    await playable(page, "Plains, Land").first().click();
    await landed(30_000);
    return;
  }
  const card = page.locator("[data-hand-card]").first();
  for (let attempt = 1; ; attempt += 1) {
    const { x, y } = await restOnHandCard(page, card);
    await page.mouse.dblclick(x, y);
    try {
      await landed(10_000);
      return;
    } catch (error) {
      if (attempt === 3) throw error;
      saw(`double-click ${attempt} on a hand card played no land`);
    }
  }
}

export async function endTurn(page: Page): Promise<GameState> {
  const { turn_number } = (await moment(page))!;
  await page.getByRole("button", { name: "End turn", exact: true }).click();
  return myMainPhase(page, turn_number);
}

/** The board's Solo menu; each layout of the board has its own chip for it. */
export async function chooseInSoloMenu(page: Page, item: string) {
  await page.getByRole("button", { name: "Solo", exact: true }).filter({ visible: true }).click();
  await page.getByRole("menuitem", { name: item, exact: true }).click();
}
