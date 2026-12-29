// The bot games of the finished solo download, in a browser as the player has it: the program plays them, the page shows
// what came of them, and Watch plays the recordings of the native program on the WASM engine. That is where the two
// engines meet: a recording that goes another way in the browser breaks off with an error, or ends otherwise.
//
// Needs the program (`playwright.package.config.ts`). What a stage was about stands in front of its error.
/// <reference lib="dom" />
import { stripVTControlCharacters } from "node:util";
import { expect, test, type Locator, type Page } from "@playwright/test";
import { addEvent, importDeck, openHome, pageErrors, PLAYER, reportFailedGames, saw } from "./soloGame";

/** Made up for these games: small creatures, tokens, and spells that take a target. It wins within ten turns or so. */
const DECK_NAME = "Test goblins";
const DECK = `Commander
1 Krenko, Mob Boss

Deck
38 Mountain
${`Goblin Guide|Goblin Lackey|Skirk Prospector|Raging Goblin|Mogg Fanatic|Goblin Arsonist|Foundry Street Denizen|Legion Loyalist
Goblin Bushwhacker|Reckless Bushwhacker|Mogg War Marshal|Goblin Piledriver|Beetleback Chief|Goblin Chieftain|Goblin King
Goblin Warchief|Goblin Matron|Goblin Rabblemaster|Legion Warboss|Goblin Instigator|Hordeling Outburst|Krenko's Command
Dragon Fodder|Goblin Offensive|Empty the Warrens|Siege-Gang Commander|Goblin Ringleader|Goblin Trashmaster|Goblin Heelcutter
Ember Hauler|Goblin Bombardment|Impact Tremors|Shared Animosity|Goblin War Drums|Goblin Assault|Quest for the Goblin Lord
Goblin Oriflamme|Hellraiser Goblin|Mudbutton Torchrunner|Stingscourger|Lightning Bolt|Shock|Lightning Strike|Fireblast
Goblin Grenade|Searing Spear|Fanatical Firebrand|Goblin Cratermaker|Goblin Motivator|Volley Veteran|Sol Ring|Mind Stone
Fire Diamond|Ruby Medallion|Vandalblast|Trumpet Blast|Goblin Gathering|Rush of Adrenaline|Brute Strength|Bloodmark Mentor
Goblin Chainwhirler`.split(/[|\n]/).map((name) => `1 ${name}`).join("\n")}`;
const GAMES = 6;
const WIPE_AFTER = 4;
/** Reading all cards, then a game after another on a machine with few processors. */
const RUN_PATIENCE = 240_000;
/** The first recording needs the engine and all cards in the browser. */
const WATCH_PATIENCE = 90_000;

/** Of the program's answers, what is compared with the page. */
interface Ending { type: string; turn?: number; reasons?: string[] }
interface Run {
  header: { id: string; state: string; counted: number; typical_win: number | null; plan_rules: number };
  summary: { won: number; lost_to_own_cards: number; crashed: number[]; stalled: number[] };
  games: { number: number; ending: Ending }[];
}
interface LogEntry {
  segments: { type: string; value?: { player_id?: number } }[];
  presentation?: { boundary?: string };
}
interface Recording {
  replay: { actions: unknown[] };
  log: LogEntry[][];
  turn_starts: number[];
  matches: "Same" | "Different";
  record: { ending: Ending; own_turns: number };
}

test.skip(!process.env.SOLO_PACKAGE && !process.env.SOLO_ADDRESS, "Needs the program of the solo download.");
test.use({ viewport: { width: 1536, height: 864 } });
reportFailedGames();

/** A part of the way. If it fails, the error begins with what it was about. */
async function stage<T>(what: string, body: () => Promise<T>): Promise<T> {
  return test.step(what, async () => {
    try {
      return await body();
    } catch (error) {
      if (error instanceof Error) error.message = `At this stage: ${what}\n${error.message}`;
      throw error;
    }
  });
}
const picture = async (page: Page, name: string) => {
  await page.screenshot({ path: test.info().outputPath(`${name}.png`), fullPage: true });
};

/** The program's own answer to what the page asks it. */
async function ask<T>(page: Page, path: string): Promise<T> {
  const answer = await page.request.get(`/solo/bots${path}`, { timeout: 120_000 });
  expect(answer.status(), `GET ${path}: ${(await answer.text()).slice(0, 300)}`).toBe(200);
  return answer.json() as Promise<T>;
}
const recordingOf = (page: Page, run: string, game: number) => ask<Recording>(page, `/runs/${run}/games/${game}/replay`);

const tile = (page: Page, name: string | RegExp) => page.getByRole("group", { name, exact: typeof name === "string" });
const controls = (page: Page) => page.getByRole("region", { name: "Replay", exact: true });
const log = (page: Page) => page.getByTestId("table-view").getByRole("region", { name: "Log", exact: true });

async function openBotTesting(page: Page) {
  await openHome(page);
  await page.getByRole("button", { name: /^Bot Testing/ }).or(page.getByRole("link", { name: /^Bot Testing/ })).first().click();
  await expect(page.getByRole("heading", { name: "Bot Testing", exact: true })).toBeVisible();
  await importDeck(page, DECK_NAME, DECK);
}

/** Press Run and wait until the last game is played. Gives the program's own results of the run. */
async function playRun(page: Page): Promise<Run> {
  await page.getByRole("spinbutton", { name: "Games", exact: true }).fill(String(GAMES));
  const before = await ask<{ id: string }[]>(page, "/runs");
  // The button is there when the cards of the deck are checked.
  await page.getByRole("button", { name: /^Run( anyway)?$/ }).click({ timeout: 90_000 });
  const began = Date.now();
  await expect(page.getByRole("progressbar", { name: DECK_NAME })).toBeVisible({ timeout: 30_000 });
  await expect(page.getByRole("status").filter({ hasText: `all ${GAMES} games are played` })).toBeVisible({ timeout: RUN_PATIENCE });
  const started = (await ask<{ id: string }[]>(page, "/runs")).filter(({ id }) => !before.some((known) => known.id === id));
  expect(started).toHaveLength(1);
  const run = await ask<Run>(page, `/runs/${started[0].id}`);
  saw(`${GAMES} games in ${Math.round((Date.now() - began) / 1000)} s: ${
    run.games.map(({ number, ending }) => `${number} ${ending.type} ${ending.turn ?? ""}`.trim()).join(", ")}`);
  expect(run.header.state).toBe("Done");
  expect({ crashed: run.summary.crashed, stalled: run.summary.stalled }).toEqual({ crashed: [], stalled: [] });
  return run;
}

/** The tiles that a run has by itself show the program's numbers. */
async function expectTiles(page: Page, { header, summary }: Run) {
  await expect(tile(page, "Typical win")).toContainText(header.typical_win === null ? "No win by turn 20" : `Turn ${header.typical_win}`);
  await expect(tile(page, "Won by turn 20")).toContainText(`${summary.won} of ${header.counted}`);
  await expect(tile(page, "Killed by its own cards")).toContainText(`${summary.lost_to_own_cards} of ${header.counted}`);
}

/** No error anywhere: not in the replay's own box, not as another message, not in the page's console. */
async function expectNoError(page: Page) {
  await expect(page.getByRole("alert")).toHaveCount(0);
  const errors = pageErrors.filter((text) => !/net::ERR_FAILED|Service worker registration failed|Failed to load resource/.test(text));
  expect(errors).toEqual([]);
}

/** The recording is on the board, at its beginning. */
async function expectOpened(page: Page, { replay, matches }: Recording) {
  await expect(controls(page)).toBeVisible({ timeout: WATCH_PATIENCE });
  await expect(controls(page)).toContainText(`Action 0 / ${replay.actions.length}`);
  await expect(page.getByTestId("table-view")).toBeVisible();
  expect(matches, "the program itself played the game as in the run").toBe("Same");
  await expect(page.getByText(/^This game went differently/)).toHaveCount(0);
}
const settled = (page: Page, timeout = 60_000) => expect(controls(page)).toHaveAttribute("aria-busy", "false", { timeout });

/** Go to the last action with the slider, as somebody does who wants to see how it ended. Gives the milliseconds. */
async function jumpToEnd(page: Page, { replay }: Recording): Promise<number> {
  const count = `Action ${replay.actions.length} / ${replay.actions.length}`;
  const began = Date.now();
  await controls(page).getByRole("slider").press("End");
  await expect(controls(page)).toContainText(count, { timeout: 60_000 });
  // The count goes ahead of the board. The log comes with the board.
  await expect(log(page)).toContainText(/Game over/, { timeout: 60_000 });
  await settled(page);
  const took = Date.now() - began;
  await expect(controls(page)).toContainText(count);
  return took;
}

/**
 * The board of the browser's engine at the last action says what the native program has recorded: whose turn it was,
 * and who was dead. The log can't show a difference, as it comes from the program.
 */
async function expectRecordedEnd(page: Page, { log, record }: Recording) {
  await expectNoError(page);
  const { type, reasons = [] } = record.ending;
  const lastTurn = log.flat().filter(({ presentation }) => presentation?.boundary === "Turn").at(-1);
  const isOwn = lastTurn?.segments.some(({ value }) => value?.player_id === PLAYER);
  await expect(page.getByRole("navigation", { name: "Turn" })).toContainText(
    isOwn ? new RegExp(`^Your turn ${record.own_turns}(?!\\d)`) : /^Opponent 1's turn/,
  );
  // A dead opponent's line says so instead of its life.
  await expect(page.getByRole("region", { name: "Opponents" }).getByRole("button", { name: /, Eliminated$/ })).toHaveCount(type === "Won" ? 1 : 0);
  if (type !== "Won" && reasons.includes("LifeTotal")) {
    await expect.poll(async () => Number(await page.locator(`[data-life-total="${PLAYER}"]`).innerText())).toBeLessThanOrEqual(0);
  }
}

/** Press a button of the controls and wait for the board, both inside the page: a step takes less than a question to it. */
const timeStep = (button: Locator) => button.evaluate(async (element) => {
  const box = element.closest("section")!;
  const began = performance.now();
  (element as HTMLButtonElement).click();
  await new Promise<void>((resolve) => {
    const look = () => (box.getAttribute("aria-busy") === "false" ? resolve() : requestAnimationFrame(look));
    requestAnimationFrame(look);
  });
  return Math.round(performance.now() - began);
});

test("a run, one of its games, a second run with a board wipe, and a third with a game plan", async ({ page }) => {
  await stage("import a deck on the Bot Testing page", () => openBotTesting(page));
  const plain = await stage(`play ${GAMES} games`, () => playRun(page));

  await stage("the results show the program's numbers", async () => {
    await page.getByRole("link", { name: "See the results" }).click();
    await expectTiles(page, plain);
    await expect(page.getByRole("region", { name: "Games" }).getByRole("listitem")).toHaveCount(GAMES);
    await expectNoError(page);
    await picture(page, "1-results");
  });

  // The longest one has the most to go wrong, and shows how long a jump takes.
  const won = plain.games.filter(({ ending }) => ending.type === "Won");
  expect(won.length, "games that were won").toBeGreaterThan(0);
  const longest = won.reduce((one, other) => ((other.ending.turn ?? 0) > (one.ending.turn ?? 0) ? other : one));
  const recording = await recordingOf(page, plain.header.id, longest.number);
  const watch = page.getByRole("link", { name: `Watch game ${longest.number}`, exact: true });

  await stage(`open game ${longest.number} with Watch`, async () => {
    await page.getByRole("radio", { name: /^Won/ }).click();
    const began = Date.now();
    await watch.click();
    await expectOpened(page, recording);
    saw(`Watch opened game ${longest.number} (${recording.replay.actions.length} actions, ${recording.turn_starts.length} turns) after ${
      ((Date.now() - began) / 1000).toFixed(1)} s`);
    await expectNoError(page);
  });

  await stage("step forward, then go from turn to turn", async () => {
    const forward = controls(page).getByRole("button", { name: "Step forward" });
    for (let step = 1; step <= 3; step += 1) {
      await forward.click();
      await settled(page);
      await expect(controls(page)).toContainText(`Action ${step} / `);
    }
    const nextTurn = controls(page).getByRole("button", { name: "Next turn" });
    for (const start of recording.turn_starts.filter((at) => at > 3).slice(0, 3)) {
      await nextTurn.click();
      await settled(page);
      await expect(controls(page)).toContainText(`Action ${start} / `);
      await expect(page.getByRole("navigation", { name: "Turn" })).toContainText(/Your turn \d+|Opponent 1's turn/);
    }
    await expectNoError(page);
    await picture(page, "2-watch");
  });

  await stage("jump to the end, which is the recorded one", async () => {
    const jump = await jumpToEnd(page, recording);
    await picture(page, "3-watch-end");
    await expectRecordedEnd(page, recording);
    const steps: number[] = [];
    const back = controls(page).getByRole("button", { name: "Step back" });
    const forward = controls(page).getByRole("button", { name: "Step forward" });
    for (let step = 0; step < 5; step += 1) steps.push(await timeStep(back));
    for (let step = 0; step < 5; step += 1) steps.push(await timeStep(forward));
    saw(`first jump to the end of ${recording.replay.actions.length} actions: ${(jump / 1000).toFixed(1)} s, with the 0.15 s in which the slider waits`);
    saw(`ten single steps there, five back and five forward: ${steps.join(", ")} ms`);
    await expectRecordedEnd(page, recording);
  });

  await stage("back to the results, at the same place", async () => {
    await page.getByRole("button", { name: "Back to the results" }).click();
    await expect(watch).toBeFocused();
    await expect(watch).toBeInViewport();
    await expect(page.getByRole("radio", { name: /^Won/ })).toBeChecked();
    await expectTiles(page, plain);
  });

  const wiped = await stage(`play ${GAMES} games with a board wipe`, async () => {
    await page.getByRole("link", { name: "Back", exact: true }).click();
    await addEvent(page, "Board wipe", WIPE_AFTER);
    return playRun(page);
  });

  await stage("compare the two runs", async () => {
    const { header: { id: first } } = plain, { header: { id: second } } = wiped;
    // The newest are at the top.
    const runs = page.getByRole("list", { name: "Earlier runs" }).getByRole("listitem");
    await expect(runs.nth(0)).toContainText("Wrath of God");
    await expect(runs.nth(1)).not.toContainText("Wrath of God");
    await runs.nth(0).getByRole("checkbox").check();
    await runs.nth(1).getByRole("checkbox").check();
    await page.getByRole("button", { name: "Compare", exact: true }).click();
    const { games, turns, turns_difference } = await ask<{ games: number; turns: { value: number }; turns_difference: string }>(
      page, `/compare?first=${first}&second=${second}`);
    expect(games).toBe(GAMES);
    const difference = tile(page, new RegExp(`^(What Wrath of God after turn ${WIPE_AFTER} costs|Difference)$`));
    await expect(difference).toContainText(turns_difference === "Clear" ? Math.abs(turns.value).toFixed(1) : "No clear difference");
    await expect(difference).toContainText("A game without a win counts as turn 21.");
    await expectTiles(page, plain);
    await expect(tile(page, "Won by turn 20")).toContainText(`${wiped.summary.won} of ${wiped.header.counted}`);
    await expectNoError(page);
    await picture(page, "4-comparison");
    saw(`the board wipe costs ${turns.value.toFixed(1)} turns (${turns_difference})`);
  });

  const box = page.getByRole("region", { name: "Game plan", exact: true });
  const rules = box.getByRole("list", { name: "Rules of the game plan" }).getByRole("listitem");

  await stage("have the program suggest a game plan, and add a rule of a card of the deck", async () => {
    await page.getByRole("link", { name: "Back", exact: true }).click();
    await page.getByRole("button", { name: "Remove event", exact: true }).click();
    await box.getByRole("button", { name: "Suggest a plan", exact: true }).click();
    // Which rules come is up to the program. The commander of this deck is always worth its mana.
    await expect(rules.filter({ hasText: "Krenko, Mob Boss" }).first()).toBeVisible({ timeout: 60_000 });
    const suggested = await rules.count();
    await box.getByRole("button", { name: "Add a rule" }).click();
    await box.getByRole("button", { name: "What the bot should do" }).click();
    await page.getByRole("option", { name: "Play early", exact: true }).click();
    await box.getByRole("button", { name: "Card", exact: true }).click();
    await page.getByRole("option", { name: "Goblin Warchief", exact: true }).click();
    await box.getByRole("button", { name: "Add", exact: true }).click();
    await expect(rules).toHaveCount(suggested + 1);
    await expect(rules.last()).toContainText("Goblin Warchief");
    // Every card in it is one of the deck, as the program calls it.
    await expect(box.getByText(/^Not in this deck/)).toHaveCount(0);
    await expectNoError(page);
    await picture(page, "5-game-plan");
  });

  const planned = await stage(`play ${GAMES} games with the game plan`, async () => {
    await expect(box.getByRole("radio", { name: "With the game plan" })).toBeChecked();
    return playRun(page);
  });

  await stage("the plan is still there after a reload, and so is what the run was told", async () => {
    expect(planned.header.plan_rules).toBeGreaterThan(1);
    expect(plain.header.plan_rules).toBe(0);
    await page.reload();
    await expect(rules).toHaveCount(planned.header.plan_rules);
  });

  await stage("compare the run with the plan and the one without it", async () => {
    const { header: { id: first } } = plain, { header: { id: second } } = planned;
    const runs = page.getByRole("list", { name: "Earlier runs" }).getByRole("listitem");
    await expect(runs.nth(0)).toContainText(`Game plan: ${planned.header.plan_rules} rules`);
    await runs.nth(0).getByRole("checkbox").check();
    // Between them is the one with the board wipe.
    await runs.nth(2).getByRole("checkbox").check();
    await page.getByRole("button", { name: "Compare", exact: true }).click();
    const { turns, turns_difference, change } = await ask<{
      turns: { value: number }; turns_difference: string; change: { plan: string };
    }>(page, `/compare?first=${first}&second=${second}`);
    expect(change.plan).toBe("Different");
    const names = page.getByRole("list", { name: "The two runs" }).getByRole("listitem");
    await expect(names.nth(0)).toContainText(/^Without the game plan/);
    await expect(names.nth(1)).toContainText(/^With the game plan/);
    // A plan that makes the deck slower brings nothing, and the page doesn't say so.
    const difference = tile(page, /^(What the game plan brings|Difference)$/);
    await expect(difference).toContainText(turns_difference === "Clear" ? Math.abs(turns.value).toFixed(1) : "No clear difference");
    await expectNoError(page);
    await picture(page, "6-plan-comparison");
    saw(`the game plan brings ${(-turns.value).toFixed(1)} turns (${turns_difference})`);
  });
});

test("every recording ends in the browser as the program says", async ({ page }) => {
  await openHome(page);
  const runs = await stage("find the runs of the test before", () => ask<{ id: string }[]>(page, "/runs"));
  test.skip(runs.length === 0, "There is no run to watch.");
  // One after another, whatever becomes of it: which games go another way says more than the first one that does.
  const wrong: string[] = [];
  for (const { id } of runs.toReversed()) {
    const { games } = await ask<Run>(page, `/runs/${id}`);
    for (const { number } of games) {
      const recording = await recordingOf(page, id, number);
      const { ending, own_turns } = recording.record;
      const name = `run ${id}, game ${number} (${recording.replay.actions.length} actions, ${ending.type} in turn ${own_turns})`;
      pageErrors.length = 0;
      try {
        await page.goto(`/replay?run=${id}&game=${number}`);
        await expectOpened(page, recording);
        await jumpToEnd(page, recording);
        await expectRecordedEnd(page, recording);
      } catch (error) {
        const said = await controls(page).getByRole("alert").allInnerTexts().catch(() => []);
        wrong.push(`${name}: ${said.join(" ") || (error instanceof Error ? stripVTControlCharacters(error.message).split(/\s*\n\s*/).slice(0, 6).join(" ") : String(error))}`);
        await picture(page, `wrong-${id}-${number}`);
      }
    }
  }
  expect(wrong).toEqual([]);
});
