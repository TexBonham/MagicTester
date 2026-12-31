// Solo games in the table view, on the real WASM engine and with the card data that the built app ships with: quick
// clicks, a wide board whose piles attack three opponents in parts, choices that lie on an opponent's side, in the library
// and in a pile, a view changed in the middle of a decision, and whole games to the win.
//
// Boards of a long game are made with the app's own debug panel. The shuffle is always the same one (`installProbe`).
/// <reference lib="dom" />
import { expect, test, type Locator, type Page } from "@playwright/test";
import type { GameState, WaitingFor } from "../src/adapter/types.ts";
import { createCards, inDebugPanel } from "./soloDebugPanel";
import {
  chooseDeck, chooseInSoloMenu, expectView, keepHand, literally, moment, openHome, permanents, playable, PLAYER, reportFailedGames,
  savedGame, saw, tablePart, undo, type HomeOptions,
} from "./soloGame";
import { installProbe, untilQuiet } from "./soloSpeedProbe";

/** Made up for these games. It makes tokens by the dozen, and asks for an X, a search, a host and a target on the way. */
const DECK = `Commander
1 Ezuri, Renegade Leader

Deck
60 Forest
${`Barkhide Troll|Basilisk Collar|Bestial Menace|Biogenic Ooze|Bonesplitter|Centaur Courser|Chatterstorm|Collective Unconscious
Colossal Dreadmaw|Craw Wurm|Durkwood Baloth|Elvish Aberration|Elvish Vanguard|Elvish Visionary|Elvish Warmaster|Elvish Warrior
Enormous Baloth|Essence Warden|Explore|Explosive Vegetation|Forgotten Ancient|Fyndhorn Elves|Garruk Wildspeaker|Hooded Hydra
Hornet Nest|Hornet Queen|Imperious Perfect|Jade Mage|Joraga Treespeaker|Loxodon Warhammer|Mycoloth|Overrun|Overwhelming Stampede
Primordial Hydra|Sporemound|Sprout Swarm|Squirrel Nest|Verdeloth the Ancient|Vivien Reid`.split(/[|\n]/).map((name) => `1 ${name}`).join("\n")}`;

// A browser window on a laptop. There the table is at its lowest, and the prompts have the least room.
test.use({ viewport: { width: 1536, height: 740 } });
test.skip(!process.env.SOLO_APP_CARDS, "Only the solo download is built with card data.");
reportFailedGames();

/** Notes which board the page draws, frame by frame. */
const watchBoards = (page: Page) => page.addInitScript(() => {
  const drawn = new Set<string>();
  Object.assign(window, { drawn });
  const look = () => {
    if (document.querySelector("[data-board-grid]")) drawn.add("classic");
    if (document.querySelector('[data-testid="table-view"]')) drawn.add("table");
    requestAnimationFrame(look);
  };
  requestAnimationFrame(look);
});
const boardsDrawn = (page: Page) => page.evaluate(() => [...(window as unknown as { drawn: Set<string> }).drawn]);

/** A game in the player's first main phase. It stops there on each of their turns, also with nothing to do. */
async function start(page: Page, opponents: 1 | 3, options: HomeOptions = {}): Promise<void> {
  await installProbe(page);
  await watchBoards(page);
  await openHome(page, { phaseStops: [{ phase: "PreCombatMain", scope: "OwnTurn" }], ...options });
  await chooseDeck(page, "Green tokens", DECK);
  await page.getByRole("radio", { name: String(opponents), exact: true }).click();
  await page.getByRole("button", { name: /^(Start Practice|Play anyway)$/ }).click({ timeout: 120_000 });
  await keepHand(page);
  await state(page, "the first main phase", inMain);
  await expectView(page, "table");
}

/** The game, once it has been saved in this state and the engine is done. */
async function state(page: Page, what: string, holds: (state: GameState) => boolean, timeout = 60_000): Promise<GameState> {
  let now: GameState | undefined;
  await expect.poll(async () => {
    now = await savedGame(page);
    return now !== undefined && holds(now);
  }, { message: what, timeout }).toBe(true);
  await untilQuiet(page, 300);
  return now!;
}
const asks = (type: WaitingFor["type"]) => ({ waiting_for }: GameState) => waiting_for.type === type;
const inMain = (now: GameState) => now.active_player === PLAYER && now.phase === "PreCombatMain" && now.stack.length === 0
  && now.waiting_for.type === "Priority" && now.waiting_for.data.player === PLAYER;

const box = (page: Page) => tablePart(page, "Your decision");
/** Press a button of the box, read first: the box drops a click that comes right after the last one, on a new question. */
async function press(page: Page, name: string | RegExp) {
  const button = box(page).getByRole("button", { name, exact: true }).first();
  await expect(button).toBeEnabled();
  await page.waitForTimeout(800);
  await button.click();
}
/** The permanents, and the opponents' too, whose names and states begin like this: "Forest, ×6, Ready". */
const tiles = (page: Page, start: string) =>
  page.locator("main [data-object-id]:not([data-player-hand] *) > button").and(page.getByRole("button", { name: new RegExp(`^${literally(start)}`) }));
const opponent = (page: Page, number: number) =>
  page.getByRole("region", { name: "Opponents" }).getByRole("button", { name: new RegExp(`^Opponent ${number},`) });
const mine = (now: GameState, name: string) => permanents(now, PLAYER).filter((object) => object.name === name);

/** Take some of the pile whose name and state are exactly these, by the question that its number asks. */
async function takeOf(page: Page, pile: string, count: number) {
  await page.locator("[data-object-id]").filter({ has: page.getByRole("button", { name: pile, exact: true }) })
    .getByRole("button", { name: /^How many of / }).click();
  for (let taken = 0; taken < count; taken += 1) await page.getByRole("button", { name: "One more", exact: true }).click();
  await page.keyboard.press("Enter");
}

/** Change to the classic board and back, as a player who wants to look something up there. */
async function visitClassicBoard(page: Page) {
  await chooseInSoloMenu(page, "Classic board");
  await expectView(page, "classic");
  await chooseInSoloMenu(page, "Table view");
  await expectView(page, "table");
}

/** The rows show every permanent of the player once, as the engine has it, and the hand and the life likewise. */
async function expectTableIsRight(page: Page) {
  await untilQuiet(page, 300);
  const shown = () => page.evaluate(() => ({
    /** Each card with the name of the tile it is on. */
    cards: Array.from(
      document.querySelectorAll<HTMLElement>('section[aria-label="Your permanents"] [data-object-id]'),
      (tile) => (tile.dataset.groupedIds ?? tile.dataset.objectId!).split(" ")
        .map((id) => [Number(id), tile.querySelector("button")!.getAttribute("aria-label")!] as const),
    ).flat(),
    hand: Array.from(document.querySelectorAll<HTMLElement>("[data-player-hand] [data-object-id]"), (card) => Number(card.dataset.objectId)),
    life: document.querySelector('[data-life-total="0"]')?.textContent,
  }));
  await expect.poll(async () => {
    const now = (await savedGame(page))!;
    const table = await shown();
    const cards = permanents(now, PLAYER);
    const labels = new Map(table.cards);
    const wrong = cards.filter(({ id, name, tapped, power, toughness }) => {
      const label = labels.get(id) ?? "";
      return !label.startsWith(name) || tapped !== /, Tapped\b/.test(label) || (power != null && !label.includes(`, ${power}/${toughness}`));
    }).map(({ id, name, tapped, power, toughness }) => `${name}, tapped ${tapped}, ${power}/${toughness}, is shown as "${labels.get(id)}"`);
    const { hand, life } = now.players[PLAYER];
    return {
      wrong, tooMany: table.cards.filter(([id]) => !now.objects[id]?.is_emblem).length - cards.length, life: table.life === String(life),
      notInHand: hand.filter((id) => !table.hand.includes(id)).map((id) => now.objects[id].name),
    };
  }, { message: "the table shows what the engine has" }).toEqual({ wrong: [], tooMany: 0, life: true, notInHand: [] });
}

test("the table is there from the first frame, and no quick click is lost", async ({ page }) => {
  await start(page, 3);
  expect(await boardsDrawn(page), "the classic board is never drawn on the way").toEqual(["table"]);
  await inDebugPanel(page, async (panel) => {
    await createCards(page, panel, "Forest", "Battlefield", 6);
    await createCards(page, panel, "Llanowar Elves", "Hand", 1);
  });
  const tapped = (count: number) =>
    state(page, `${count} Forests are tapped`, (now) => mine(now, "Forest").filter((land) => land.tapped).length === count);

  await tiles(page, "Forest, ×6, Ready").click({ clickCount: 5 });
  await tapped(5);
  await expect(tiles(page, "Forest, ×5, Tapped")).toHaveCount(1);
  for (let left = 4; left >= 0; left -= 1) {
    await undo(page).click();
    await tapped(left);
  }

  // A land, and at once the spell for it.
  const elves = playable(page, "Llanowar Elves");
  await elves.scrollIntoViewIfNeeded();
  const { x, y } = (await elves.boundingBox())!;
  await tiles(page, "Forest, ×6, Ready").click();
  await page.mouse.click(x + 50, y + 40);
  await state(page, "the Elves are cast", (now) => mine(now, "Llanowar Elves").length === 1);
  await expectTableIsRight(page);
});

test("what is clicked in one go is done in that order: lands and Pay, lands and Undo", async ({ page }) => {
  await start(page, 3, { spellPaymentMode: "manual" });
  await inDebugPanel(page, async (panel) => {
    await createCards(page, panel, "Forest", "Battlefield", 6);
    await createCards(page, panel, "Trained Armodon", "Hand", 1);
  });
  const taps = (now: GameState) => mine(now, "Forest").filter((land) => land.tapped).length;

  await playable(page, "Trained Armodon").click();
  await state(page, "the payment", asks("ManaPayment"));
  const pay = box(page).getByRole("button", { name: "Pay", exact: true });
  await expect(pay).toBeEnabled();
  await tiles(page, "Forest, ×6, Ready").click({ clickCount: 3 });
  await pay.click();
  await playUntil(page, (now) => mine(now, "Trained Armodon").length === 1);
  const paid = await state(page, "the creature is there", inMain);
  expect(taps(paid), "no land is tapped for nothing").toBe(3);
  expect(paid.players[PLAYER].mana_pool.mana).toHaveLength(0);
  await expectTableIsRight(page);

  // One more land, and then two and Undo in one go: the first stays tapped.
  await tiles(page, "Forest, ×3, Ready").click();
  await state(page, "a fourth land is tapped", (now) => taps(now) === 4);
  await tiles(page, "Forest, ×2, Ready").click({ clickCount: 2 });
  await undo(page).click();
  await untilQuiet(page, 600);
  // Undo takes back the tap that the engine was at work on: the first of the two, or the second.
  expect([4, 5]).toContain(taps((await savedGame(page))!));
  await expectTableIsRight(page);
});

test("piles attack three opponents in parts, and a change of the view in between loses nothing", async ({ page }) => {
  await start(page, 3);
  await inDebugPanel(page, async (panel) => {
    await createCards(page, panel, "Forest", "Battlefield", 7);
    await createCards(page, panel, "Scute Swarm", "Battlefield", 6, true);
    await createCards(page, panel, "Forest", "Hand", 2);
    // With an instant in hand the game stops at the beginning of combat.
    await createCards(page, panel, "Beast Within", "Hand", 1);
  });
  const swarm = "Scute Swarm token";
  const playForest = async (swarms: number) => {
    await playable(page, "Forest, Land").first().click();
    await state(page, `${swarms} Swarms`, (now) => inMain(now) && mine(now, "Scute Swarm").length === swarms);
  };
  await playForest(12);
  await endTurn(page);
  await playForest(24);
  await expect(tiles(page, `${swarm}, ×12, 1/1`)).toHaveCount(1);
  await expect(tiles(page, `${swarm}, ×12, Just arrived, 1/1`)).toHaveCount(1);

  // One press leads to the attack, and one Undo back.
  await press(page, "Attack");
  await state(page, "the choice of attackers", asks("DeclareAttackers"));
  await undo(page).click();
  await state(page, "the main phase again", inMain);
  await press(page, "Attack");
  await state(page, "the choice of attackers", asks("DeclareAttackers"));

  await opponent(page, 1).click();
  await takeOf(page, `${swarm}, ×12, 1/1`, 5);
  await opponent(page, 2).click();
  await takeOf(page, `${swarm}, ×7, 1/1`, 4);
  await visitClassicBoard(page);
  await opponent(page, 3).click();
  await tiles(page, `${swarm}, ×3, 1/1`).click();

  await expect(box(page).getByRole("heading")).toHaveText("12 attackers, 12 damage");
  for (const [number, damage] of [[1, 5], [2, 4], [3, 3]]) {
    await expect(opponent(page, number)).toHaveAccessibleName(new RegExp(`, ${damage} damage coming$`));
  }
  const before = (await savedGame(page))!;
  await press(page, "Confirm attack");
  await state(page, "the attack is declared", (now) => mine(now, "Scute Swarm").filter(({ tapped }) => tapped).length === 12);
  await expectTableIsRight(page);
  await press(page, "End turn");
  const after = await state(page, "the damage is dealt", (now) => now.active_player !== PLAYER);
  expect(after.players.slice(1).map(({ life }, at) => before.players[at + 1].life - life)).toEqual([5, 4, 3]);
});

/** End the turn and pass through those of the opponents, answering what the game asks on the way. */
async function endTurn(page: Page) {
  const { turn_number } = (await moment(page))!;
  await press(page, "End turn");
  await playUntil(page, (now) => inMain(now) && now.turn_number > turn_number);
}

test("a sacrifice of five, a target on an opponent's side and a search are chosen, over a change of the view", async ({ page }) => {
  await start(page, 3);
  await endTurn(page);
  await inDebugPanel(page, async (panel) => {
    await createCards(page, panel, "Forest", "Battlefield", 14);
    await createCards(page, panel, "Westvale Abbey", "Battlefield", 1);
    await createCards(page, panel, "Scute Swarm", "Battlefield", 8, true);
    for (const name of ["Acidic Slime", "Rampant Growth"]) await createCards(page, panel, name, "Hand", 1);
  });

  await tiles(page, "Westvale Abbey").click();
  await press(page, /Sacrifice five creatures/i);
  await state(page, "the cost", asks("PayCost"));
  await takeOf(page, "Scute Swarm token, ×8, Just arrived, 1/1, Can be chosen", 5);
  await visitClassicBoard(page);
  await press(page, "Sacrifice (5/5)");
  await state(page, "five creatures are gone", (now) => mine(now, "Scute Swarm").length === 3);
  await playUntil(page, inMain);
  await expect(tiles(page, "Ormendahl, Profane Prince")).toHaveCount(1);
  await expectTableIsRight(page);

  await playable(page, "Acidic Slime").click();
  const asked = await state(page, "the Slime asks for a target", asks("TriggerTargetSelection"));
  await expect(box(page).getByRole("heading")).toHaveText("Choose a target permanent");
  await visitClassicBoard(page);
  // Their rows have opened by themselves.
  await page.getByRole("group", { name: "Opponent 2: Permanents" }).getByRole("button", { name: /, Can be chosen$/ }).first().click();
  await state(page, "the land is destroyed", (now) => inMain(now) && permanents(now, 2).length === permanents(asked, 2).length - 1);
  await expectTableIsRight(page);

  await playable(page, "Rampant Growth").click();
  const searching = await state(page, "the search", asks("SearchChoice"));
  await press(page, /^Forest/);
  await press(page, "Confirm");
  await state(page, "the land is there", (now) => mine(now, "Forest").length === mine(searching, "Forest").length + 1);
  await playUntil(page, inMain);
  await expectTableIsRight(page);
});

/** What a player sees who only reads the decision box and clicks what is offered. */
const offered = (page: Page) => page.evaluate(() => {
  const root = document.querySelector('[data-testid="table-view"]');
  const decision = root?.querySelector('section[aria-label="Your decision"]');
  const nameOf = (button: Element) => button.getAttribute("aria-label") ?? button.textContent!;
  return {
    over: /VICTORY|DEFEAT|DRAW/.exec(document.body.innerText)?.[0],
    title: decision?.querySelector("h2, h3")?.textContent ?? "",
    /** The box shows a prompt, and not one of the turn's own decisions. */
    prompt: decision?.querySelector("[data-table-decision]") === null,
    buttons: Array.from(decision?.querySelectorAll("button") ?? [], (button, at) => ({
      at, name: nameOf(button), usable: !button.disabled && !button.closest("[data-box-tools]"), pressed: button.getAttribute("aria-pressed") === "true",
    })).filter(({ usable }) => usable),
    hand: Array.from(root?.querySelectorAll<HTMLElement>("[data-player-hand] [data-object-id]") ?? [], (card) => ({
      id: card.dataset.objectId!, name: nameOf(card.querySelector("button")!),
    })).filter(({ name }) => !name.endsWith("Can't be played now")),
    choosable: Array.from(root?.querySelectorAll("main button") ?? [], nameOf).filter((name) => name.endsWith(", Can be chosen")).length,
  };
});
type Offered = Awaited<ReturnType<typeof offered>>;

const GOES_ON = /^(Confirm|Done|Pay|Yes|Choose|Keep|Cast|Activate|Discard \(|Sacrifice|Tap|Put|Take|Exile|Command Zone)/;
const GIVES_UP = /^(Cancel|Skip|Decline|No$|Clear|Invert|Select all|Keep instead|Discard instead|Move |Pay \d+ life\b)/;

/** The answers to a prompt, the most promising first: a button by its place in the box, or a card on the table. */
function answersTo({ buttons, choosable }: Offered): (number | "card")[] {
  const open = buttons.filter(({ pressed }) => !pressed);
  const which = (holds: (name: string) => boolean) => open.filter(({ name }) => holds(name)).map(({ at }) => at);
  return [
    ...which((name) => GOES_ON.test(name) && !GIVES_UP.test(name)),
    ...(choosable > 0 ? ["card" as const] : []),
    ...which((name) => !GOES_ON.test(name) && !GIVES_UP.test(name)),
    ...which((name) => GIVES_UP.test(name)),
  ];
}

/** The kinds of cards in the order in which they are played. Instants stay in the hand. */
const PLAYED = [/, Land\b/, /, (Commander|Creature)\b/, /, (Artifact|Enchantment|Planeswalker|Sorcery)\b/];

/** What `playUntil` did in this test, for a game that ends in another way than it should. */
const diary: string[] = [];
test.beforeEach(() => { diary.length = 0; });

/**
 * Play on by what the box offers until `done`, or to the end of the game, which it gives back. On the player's own turns
 * it plays a land and every spell it can, and attacks with everything, where `turns` says so; otherwise it passes.
 */
async function playUntil(page: Page, done: (now: GameState) => boolean, turns: "pass" | "play" = "pass", limit = 180_000): Promise<string | undefined> {
  const button = (at: number) => box(page).getByRole("button").nth(at);
  const tried = new Set<string>();
  const played = new Set<string>();
  let turn = 0;
  for (const until = Date.now() + limit; Date.now() < until;) {
    await untilQuiet(page, 250);
    const now = await offered(page);
    if (now.over) return now.over;
    const game = await savedGame(page);
    if (game && done(game)) return undefined;
    if (game && game.turn_number !== turn) {
      turn = game.turn_number;
      played.clear();
      tried.clear();
      diary.push(`Turn ${turn}: ${game.players.map(({ life }) => life).join("/")} life, ${permanents(game, PLAYER).length} permanents`);
      if (turns === "play") await expectTableIsRight(page);
    }
    let next: Locator | undefined;
    if (now.prompt) {
      const question = JSON.stringify([now.title, now.buttons, now.choosable]);
      const answers = answersTo(now);
      // The same question can come again, from another trigger: then it gets the first answer again.
      const answer = answers.find((each) => !tried.has(`${question} ${each}`)) ?? answers.at(0);
      if (answer !== undefined) {
        tried.add(`${question} ${answer}`);
        diary.push(`${now.title}: ${answer === "card" ? "a card" : now.buttons.find(({ at }) => at === answer)!.name}`);
        next = answer === "card" ? page.getByRole("main").getByRole("button", { name: /, Can be chosen$/ }).first() : button(answer);
      }
    } else {
      const offers = (names: RegExp) => now.buttons.find(({ name }) => names.test(name));
      const main = turns === "play" && now.title === "Your main phase";
      const spells = main ? now.hand.filter(({ id }) => !played.has(id)) : [];
      const spell = PLAYED.map((kind) => spells.find(({ name }) => kind.test(name))).find((found) => found !== undefined);
      if (spell) {
        played.add(spell.id);
        diary.push(spell.name);
        next = page.locator(`[data-player-hand] [data-object-id="${spell.id}"] > button`);
      } else {
        const decision = (now.title === "Choose your attackers" ? offers(/^Attack with everything$/) : undefined)
          ?? offers(/^(Confirm attack|Resolve|Choose attackers)$/) ?? (main ? offers(/^Attack$/) : undefined)
          ?? offers(/^(End turn|Pass All)$/) ?? now.buttons.at(0);
        if (decision) {
          diary.push(`${now.title}: ${decision.name}`);
          next = button(decision.at);
        }
      }
    }
    // What was offered can be gone by the time of the click: then it is read again.
    if (next) await next.click({ timeout: 3000 }).catch(() => {});
    else await page.waitForTimeout(300);
  }
  throw new Error(`Not done after ${limit / 1000} s. The box: ${JSON.stringify(await offered(page))}\n${diary.slice(-40).join("\n")}`);
}

for (const opponents of [1, 3] as const) {
  test(`a whole game is played to the win, against ${opponents}`, async ({ page }) => {
    test.setTimeout(1_200_000);
    await start(page, opponents);
    const from = Date.now();

    const end = await playUntil(page, () => false, "play", 900_000);

    saw(`${end} after ${Math.round((Date.now() - from) / 1000)} s`);
    expect(end, diary.slice(-80).join("\n")).toBe("VICTORY");
    await expect(box(page).getByRole("heading")).toHaveText("The game is over");
  });
}
