import { act, cleanup, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { TFunction } from "i18next";
import { MemoryRouter, Route, Routes, useLocation } from "react-router";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import {
  ACTIVE_DECK_KEY, BOT_EVENTS_KEY, RANDOM_DECK_SELECTION, SOLO_EVENTS_KEY, STORAGE_KEY_PREFIX, loadSavedDeckPlan, saveDeckOrigins,
} from "../../constants/storage";
import { buildSoloDeckList } from "../../providers/GameProvider";
import type { RunChange } from "../../services/botRuns";
import type { ParsedDeck } from "../../services/deckParser";
import type { GamePlan, PlanRule } from "../../services/gamePlan";
import type { SoloEvent } from "../../services/soloEvents";
import { FakeBotLab, SUMMARY, UNREADABLE, runComparison, runGames, runHeader } from "../../test/helpers/fakeBotLab";
import { BotTestingPage } from "../BotTestingPage";

const deckPicker = vi.hoisted(() => ({ props: null as null | { onSelectDeck?: (name: string) => void } }));

/** Knows every card but "Sol Rign", and cannot play "Planar Nexus" properly. */
const engine = vi.hoisted(() => ({
  warmCardDatabase: async () => {},
  checkDeckCompatibility: async ({ main_deck }: { main_deck: string[] }) => ({
    unknown_cards: main_deck.filter((name) => name === "Sol Rign"),
    coverage: {
      total_unique: 2,
      supported_unique: 2,
      unsupported_cards: main_deck.filter((name) => name === "Planar Nexus").map((name) => ({ name, gaps: ["Static:type"] })),
    },
  }),
  query: async () => "Ready",
  getCardFaceData: async () => null,
  checkDeckPrintingsBounds: async () => {},
}));

vi.mock("../../audio/useAudioContext", () => ({ useAudioContext: () => undefined }));
vi.mock("../../adapter/wasm-adapter", () => ({ getSharedAdapter: () => engine }));
vi.mock("../../components/menu/MyDecks", () => ({
  MyDecks: (props: NonNullable<typeof deckPicker.props>) => {
    deckPicker.props = props;
    return null;
  },
}));
vi.mock("../../services/aiDeckCatalog", async (importOriginal) => {
  const catalog = { candidates: [], allCandidates: [], loading: false, error: null, requestKey: null };
  return {
    ...await importOriginal<typeof import("../../services/aiDeckCatalog")>(),
    useAiDeckCatalog: () => catalog,
  };
});
vi.mock("../../stores/cardDataStore", () => {
  const store = (selector: (state: { status: string }) => unknown) => selector({ status: "ready" });
  store.getState = () => ({ warm: async () => {} });
  return { useCardDataStore: store };
});

const t = ((key: string) => key) as unknown as TFunction<["game", "multiplayer"]>;
const WIPE: SoloEvent = { kind: "boardWipe", afterTurn: 5, card: "Wrath of God" };
const CLOSED = "The black window is closed. Start start.bat again to see your runs.";

let lab: FakeBotLab;
let user: ReturnType<typeof userEvent.setup>;

function saveDeck(name: string, main: ParsedDeck["main"], gamePlan?: GamePlan) {
  localStorage.setItem(
    STORAGE_KEY_PREFIX + name,
    JSON.stringify({ main, sideboard: [], commander: ["Krenko, Mob Boss"], gamePlan }),
  );
}

function AddressProbe() {
  const { pathname, search } = useLocation();
  return <div data-testid="address">{pathname + search}</div>;
}

/** Lets the page ask again after a second, as often as `seconds` says. */
const pass = (seconds: number) => act(() => vi.advanceTimersByTimeAsync(seconds * 1000));

async function openPage(address = "/bots", state?: object) {
  const [pathname, search = ""] = address.split("?");
  render(
    <MemoryRouter initialEntries={[{ pathname, search: search && `?${search}`, state }]}>
      <AddressProbe />
      <Routes>
        <Route path="/bots" element={<BotTestingPage />} />
        <Route path="*" element={null} />
      </Routes>
    </MemoryRouter>,
  );
  await pass(0.5);
}

/** Where the page says how a run has ended. The box of the game plan has a region of its own. */
const ending = () => screen.getAllByRole("status")[0];
const runButton = () => screen.getByRole("button", { name: /^(Run|Run anyway|Starting…|Checking cards…)$/ });

async function startRun() {
  await waitFor(() => expect(runButton()).toBeEnabled());
  await user.click(runButton());
  return screen.findByRole("progressbar");
}

function setVisibility(state: DocumentVisibilityState) {
  vi.spyOn(document, "visibilityState", "get").mockReturnValue(state);
  act(() => void document.dispatchEvent(new Event("visibilitychange")));
}

beforeEach(() => {
  vi.useFakeTimers({ shouldAdvanceTime: true });
  user = userEvent.setup({ advanceTimers: (ms) => vi.advanceTimersByTimeAsync(ms) });
  localStorage.clear();
  sessionStorage.clear();
  saveDeck("Goblins", [{ name: "Mountain", count: 99 }]);
  localStorage.setItem(ACTIVE_DECK_KEY, "Goblins");
  lab = new FakeBotLab();
  vi.stubGlobal("fetch", lab.fetch);
});

afterEach(async () => {
  cleanup();
  // What the page was still about to ask goes to the faked program, not to the network.
  await vi.advanceTimersByTimeAsync(200);
  vi.useRealTimers();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe("BotTestingPage — set up", () => {
  it("starts 500 games against one opponent with the deck list of a solo game", async () => {
    await openPage();
    expect(screen.getByRole("heading", { name: "Bot Testing" })).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "Goblins" })).toBeInTheDocument();
    await startRun();

    expect(lab.starts).toEqual([{
      deck_name: "Goblins",
      deck_list: (await buildSoloDeckList(t, "Goblins", 1, [])).deckList,
      games: 500,
    }]);
  });

  it("sends the games, the opponents and the events that were chosen", async () => {
    localStorage.setItem(BOT_EVENTS_KEY, JSON.stringify([WIPE]));
    await openPage();
    const games = screen.getByRole("spinbutton", { name: "Games" });
    await user.clear(games);
    await user.type(games, "40");
    await user.click(screen.getByRole("radio", { name: "3" }));
    await startRun();

    const { deckList } = await buildSoloDeckList(t, "Goblins", 3, [WIPE]);
    expect(lab.starts).toEqual([{ deck_name: "Goblins", deck_list: deckList, games: 40 }]);
    expect(deckList.ai_decks).toHaveLength(2);
    expect(lab.starts[0].deck_list.scheduled_events).toEqual([
      { after_turn: 5, card: "Wrath of God", aim: "BestTarget" },
    ]);
  });

  it("keeps its own list of events beside Solo Practice's", async () => {
    localStorage.setItem(SOLO_EVENTS_KEY, JSON.stringify([WIPE, WIPE]));
    await openPage();

    expect(screen.queryByRole("textbox", { name: "Card" })).toBeNull();
    await user.click(screen.getByRole("button", { name: "Add event" }));

    expect(JSON.parse(localStorage.getItem(BOT_EVENTS_KEY)!)).toEqual([WIPE]);
    expect(JSON.parse(localStorage.getItem(SOLO_EVENTS_KEY)!)).toEqual([WIPE, WIPE]);
  });

  it("takes no more games than the program allows", async () => {
    lab.lab = { ...lab.lab, max_games: 3000 };
    await openPage();
    const games = screen.getByRole("spinbutton", { name: "Games" });

    expect(games).toHaveAttribute("max", "3000");
    expect(games).toHaveAttribute("min", "1");
    expect(screen.getByText(/by your turn 20 counts as no win/)).toBeInTheDocument();
  });

  it("refuses a number that isn't allowed, and doesn't cut it short", async () => {
    await openPage();
    const games = screen.getByRole("spinbutton", { name: "Games" });
    await user.clear(games);
    await user.type(games, "9000");

    expect(games).toHaveValue(9000);
    expect(games).toBeInvalid();
    expect(screen.getByText("Choose from 1 to 5,000 games.")).toBeInTheDocument();
    expect(runButton()).toBeDisabled();

    await user.type(games, "{Backspace}");
    expect(screen.queryByText("Choose from 1 to 5,000 games.")).toBeNull();
    await startRun();
    expect(lab.starts[0].games).toBe(900);
  });

  it("runs the deck that it names, whatever another tab has made active", async () => {
    saveDeck("Elves", [{ name: "Forest", count: 99 }]);
    await openPage();
    localStorage.setItem(ACTIVE_DECK_KEY, "Elves");
    await startRun();

    expect(lab.starts[0].deck_name).toBe("Goblins");
    expect(new Set(lab.starts[0].deck_list.player.main_deck)).toEqual(new Set(["Mountain"]));
  });

  it("refuses a deck that another tab has deleted", async () => {
    await openPage();
    await waitFor(() => expect(runButton()).toBeEnabled());
    localStorage.removeItem(`${STORAGE_KEY_PREFIX}Goblins`);
    await user.click(runButton());

    expect(await screen.findByRole("alert")).toHaveTextContent("Could not load deck. Try re-importing it.");
    expect(lab.starts).toEqual([]);
  });

  it("keeps the settings while a run is looked at", async () => {
    lab.runs = [runHeader()];
    await openPage();
    const games = () => screen.getByRole("spinbutton", { name: "Games" });
    await user.clear(games());
    await user.type(games(), "40");
    await user.click(screen.getByRole("radio", { name: "3" }));
    await user.click(screen.getByRole("link", { name: /^Open/ }));
    await user.click(screen.getByRole("link", { name: "Back" }));

    expect(games()).toHaveValue(40);
    expect(screen.getByRole("radio", { name: "3" })).toBeChecked();
  });

  it("checks the cards as Solo Practice does", async () => {
    saveDeck("Typo", [{ name: "Sol Rign", count: 1 }, { name: "Mountain", count: 98 }]);
    saveDeck("Nexus", [{ name: "Planar Nexus", count: 1 }, { name: "Mountain", count: 98 }]);
    localStorage.setItem(ACTIVE_DECK_KEY, "Typo");
    await openPage();

    expect(await screen.findByText("Sol Rign")).toBeInTheDocument();
    expect(runButton()).toBeDisabled();

    act(() => deckPicker.props?.onSelectDeck?.("Nexus"));
    expect(await screen.findByText("Planar Nexus")).toBeInTheDocument();
    await waitFor(() => expect(runButton()).toHaveTextContent("Run anyway"));
    expect(runButton()).toBeEnabled();
  });

  it("leads to the deck, and from there back to this page", async () => {
    saveDeck("Typo", [{ name: "Sol Rign", count: 1 }]);
    localStorage.setItem(ACTIVE_DECK_KEY, "Typo");
    await openPage();
    await user.click(await screen.findByRole("button", { name: "Edit Typo" }));

    const address = new URL(screen.getByTestId("address").textContent!, "http://localhost");
    expect(address.pathname).toBe("/deck-builder");
    expect(address.searchParams.get("deck")).toBe("Typo");
    expect(address.searchParams.get("returnTo")).toBe("/bots");
  });
});

describe("BotTestingPage — the game plan", () => {
  const EARLY: PlanRule = { type: "PlayEarly", card: "Krenko, Mob Boss" };
  const PLAN: GamePlan = { rules: [EARLY, { type: "FindFirst", wanted: [{ type: "NewOfType", subtype: "Goblin" }] }] };
  const planned = (plan: GamePlan = PLAN) => saveDeck("Goblins", [{ name: "Mountain", count: 99 }], plan);
  const NEWER = "Want to tell the bot how this deck wins? A newer download can do that.";
  const LEFT_OUT = "This version doesn't know game plans, so a run leaves the plan of this deck out. A newer download can follow it.";
  const box = () => screen.getByRole("region", { name: "Game plan" });
  const press = (name: string | RegExp) => user.click(within(box()).getByRole("button", { name }));

  it("is played with, when the deck has one", async () => {
    planned();
    await openPage();
    expect(box()).toHaveTextContent("Krenko, Mob Boss");
    await startRun();

    expect(lab.starts[0].plan).toEqual(PLAN);
    lab.change(lab.runs[0].id, { state: "Done", finished: 500 });
    await pass(1.1);
    expect(within(screen.getByRole("list", { name: "Earlier runs" })).getByText("Game plan: 2 rules")).toBeInTheDocument();
  });

  it("stays out of a run without it, and that choice stays while a run is looked at", async () => {
    planned();
    lab.runs = [runHeader()];
    await openPage();
    await user.click(screen.getByRole("radio", { name: "Without it" }));
    await user.click(screen.getByRole("link", { name: /^Open/ }));
    await user.click(screen.getByRole("link", { name: "Back" }));
    expect(screen.getByRole("radio", { name: "Without it" })).toBeChecked();
    await startRun();

    expect(lab.starts[0]).not.toHaveProperty("plan");
  });

  it("is saved with the deck at each change, and is gone with its last rule", async () => {
    planned();
    await openPage();
    await press("Move up: Find first, a Goblin you don't have yet");
    await waitFor(() => expect(loadSavedDeckPlan("Goblins")).toEqual({ rules: [...PLAN.rules].reverse() }));
    await press("Remove: Find first, a Goblin you don't have yet");
    await press("Remove: Play early, Krenko, Mob Boss");
    await waitFor(() => expect(loadSavedDeckPlan("Goblins")).toBeNull());
    await startRun();

    // A run with an empty plan is one without.
    expect(lab.starts[0]).not.toHaveProperty("plan");
  });

  it("belongs to the deck that is chosen", async () => {
    planned();
    saveDeck("Elves", [{ name: "Forest", count: 99 }]);
    await openPage();
    await press("Add a rule");
    act(() => deckPicker.props?.onSelectDeck?.("Elves"));
    expect(box()).toHaveTextContent("Elves");
    expect(box()).toHaveTextContent("Tell the bot how this deck wins.");
    expect(within(box()).queryByRole("form")).toBeNull();
    act(() => deckPicker.props?.onSelectDeck?.("Goblins"));
    expect(box()).toHaveTextContent("Krenko, Mob Boss");

    // Nobody knows yet which deck that will be.
    act(() => deckPicker.props?.onSelectDeck?.(RANDOM_DECK_SELECTION));
    expect(screen.queryByRole("region", { name: "Game plan" })).toBeNull();
  });

  it("is suggested for the cards of the deck, whatever else is set", async () => {
    localStorage.setItem(BOT_EVENTS_KEY, JSON.stringify([WIPE]));
    lab.suggestion = PLAN;
    await openPage();
    await user.click(screen.getByRole("radio", { name: "3" }));
    await press("Suggest a plan");

    await waitFor(() => expect(loadSavedDeckPlan("Goblins")).toEqual(PLAN));
    expect(lab.asked[0]).toEqual((await buildSoloDeckList(t, "Goblins", 1, [])).deckList);
    expect(box()).toHaveTextContent("2 rules suggested.");
  });

  it("leaves alone what the player sets while the program still thinks about a suggestion", async () => {
    planned();
    lab.suggestion = { rules: [EARLY] };
    let answer = () => {};
    lab.thinking = new Promise((resolve) => { answer = resolve; });
    await openPage();
    await press("Suggest a plan");
    await user.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Replace" }));

    const games = screen.getByRole("spinbutton", { name: "Games" });
    await user.clear(games);
    await user.type(games, "20");
    await user.click(screen.getByRole("radio", { name: "3" }));
    await user.click(screen.getByRole("radio", { name: "Without it" }));
    answer();
    await waitFor(() => expect(box()).toHaveTextContent("1 rule suggested."));

    expect(games).toHaveValue(20);
    expect(screen.getByRole("radio", { name: "Without it" })).toBeChecked();
    await startRun();
    expect(lab.starts[0]).toMatchObject({ games: 20 });
    expect(lab.starts[0].deck_list.ai_decks).toHaveLength(2);
    expect(lab.starts[0]).not.toHaveProperty("plan");
  });

  it("is chosen again with another deck, and with the first rules of a deck", async () => {
    planned();
    saveDeck("Elves", [{ name: "Forest", count: 99 }], { rules: [EARLY] });
    lab.suggestion = { rules: [EARLY] };
    await openPage();
    const withPlan = () => screen.getByRole("radio", { name: "With the game plan" });
    await user.click(screen.getByRole("radio", { name: "Without it" }));
    // The deck list names the chosen deck again whenever it is shown.
    act(() => deckPicker.props?.onSelectDeck?.("Goblins"));
    expect(withPlan()).not.toBeChecked();
    act(() => deckPicker.props?.onSelectDeck?.("Elves"));
    expect(withPlan()).toBeChecked();

    await user.click(screen.getByRole("radio", { name: "Without it" }));
    await press(/^Remove: Play early/);
    expect(screen.queryByRole("radio", { name: "Without it" })).toBeNull();
    await press("Suggest a plan");
    await waitFor(() => expect(withPlan()).toBeChecked());
    await startRun();
    expect(lab.starts[0]).toMatchObject({ deck_name: "Elves", plan: { rules: [EARLY] } });
  });

  it("says in the box why there is no suggestion", async () => {
    lab.planRefusal = { status: 400, body: { type: "NotACommanderDeck", reason: "60 cards" } };
    await openPage();
    await press("Suggest a plan");
    expect(await within(box()).findByRole("alert")).toHaveTextContent("This deck can't be played: 60 cards");

    lab.planRefusal = { status: 500, body: { type: "Failed", reason: "a hole" } };
    await press("Suggest a plan");
    await waitFor(() => expect(within(box()).getByRole("alert")).toHaveTextContent("There is no suggestion. Try again."));
  });

  it("notices a closed window at the suggestion, too", async () => {
    await openPage();
    await waitFor(() => expect(runButton()).toBeEnabled());
    lab.closed = true;
    await press("Suggest a plan");
    expect(await screen.findByText(CLOSED)).toBeInTheDocument();
    expect(within(box()).getByRole("button", { name: "Suggest a plan" })).toHaveAttribute("aria-disabled", "true");
  });

  it("isn't dropped without a word by a program from before there were plans", async () => {
    planned();
    lab.lab = { ...lab.lab, plans: undefined };
    await openPage();
    expect(screen.queryByRole("region", { name: "Game plan" })).toBeNull();
    expect(screen.getByText(LEFT_OUT)).toBeInTheDocument();
    expect(screen.queryByText(NEWER)).toBeNull();
    await startRun();

    expect(lab.starts[0]).not.toHaveProperty("plan");
    expect(lab.asked).toEqual([]);
    expect(loadSavedDeckPlan("Goblins")).toEqual(PLAN);
  });

  it("is only offered by a newer download, where a deck has none", async () => {
    lab.lab = { ...lab.lab, plans: undefined };
    await openPage();
    expect(screen.getByText(NEWER)).toBeInTheDocument();
    expect(screen.queryByText(LEFT_OUT)).toBeNull();
  });

  it("says so when an older program was started beside the open page and has left the plan out", async () => {
    planned();
    await openPage();
    await waitFor(() => expect(runButton()).toBeEnabled());
    lab.lab = { ...lab.lab, plans: undefined };
    await startRun();

    expect(lab.starts[0].plan).toEqual(PLAN);
    expect(await screen.findByText(/^This run is played without the game plan/)).toBeInTheDocument();
    expect(await screen.findByText(LEFT_OUT)).toBeInTheDocument();
    expect(screen.queryByRole("region", { name: "Game plan" })).toBeNull();
  });

  it("isn't sent with a rule that this version can't read", async () => {
    planned({ rules: [EARLY, { type: "PlayLate", card: "Mountain" } as unknown as PlanRule] });
    await openPage();
    await waitFor(() => expect(within(box()).getByText("Unknown rule")).toBeInTheDocument());
    expect(runButton()).toBeDisabled();
    await user.click(screen.getByRole("radio", { name: "Without it" }));
    await waitFor(() => expect(runButton()).toBeEnabled());
    await user.click(screen.getByRole("radio", { name: "With the game plan" }));
    await press("Remove: Unknown rule");
    await startRun();
    expect(lab.starts[0].plan).toEqual({ rules: [EARLY] });
  });

  it("isn't sent with more rules than the program takes", async () => {
    lab.lab = { ...lab.lab, max_plan_rules: 2 };
    planned({ rules: [...PLAN.rules, EARLY] });
    await openPage();
    await waitFor(() => expect(within(box()).getByText("A game plan can have up to 2 rules.")).toBeInTheDocument());
    expect(runButton()).toBeDisabled();
    await user.click(screen.getByRole("radio", { name: "Without it" }));
    await waitFor(() => expect(runButton()).toBeEnabled());
    await user.click(screen.getByRole("radio", { name: "With the game plan" }));
    await press(/^Remove: Find first/);
    await startRun();
    expect(lab.starts[0].plan).toEqual({ rules: [EARLY, EARLY] });
  });

  it("is kept for this visit when the deck comes from a feed", async () => {
    saveDeckOrigins({ Goblins: "daily" });
    lab.suggestion = PLAN;
    await openPage();
    await press("Suggest a plan");
    await waitFor(() => expect(box()).toHaveTextContent("until you close this tab"));
    expect(loadSavedDeckPlan("Goblins")).toBeNull();
    await startRun();
    expect(lab.starts[0].plan).toEqual(PLAN);
  });

  it("drops the reason of a refused start, as every other setting does", async () => {
    planned();
    lab.refusal = { status: 400, body: { type: "Opponents" } };
    await openPage();
    await waitFor(() => expect(runButton()).toBeEnabled());
    await user.click(runButton());
    await screen.findByText("Choose one, two or three opponents.");
    await press(/^Remove: Find first/);
    expect(screen.queryByText("Choose one, two or three opponents.")).toBeNull();
  });

  it("is measured against the run without it, also when the run with it is the older one", async () => {
    const change = { events: "Same", plan: "Different" } as const;
    lab.runs = [runHeader({ id: "1-2" }), runHeader({ id: "1-1", plan_rules: 2 })];
    lab.comparisons.set("1-1 1-2", runComparison({ turns: { value: 1.27, margin: 0.41 }, change }));
    lab.comparisons.set("1-2 1-1", runComparison({ turns: { value: -1.27, margin: 0.41 }, change }));
    await openPage("/bots?run=1-1&run=1-2");

    expect(await screen.findByRole("group", { name: "What the game plan brings" })).toHaveTextContent("1.3 turns sooner");
    const key = within(screen.getByRole("list", { name: "The two runs" })).getAllByRole("listitem");
    expect(key.map((run) => run.textContent)).toEqual([expect.stringMatching(/^Without the game plan/), expect.stringMatching(/^With the game plan/)]);
  });

  it("isn't measured against a run of another version of the program", async () => {
    const change = { events: "Same", plan: "Different" } as const;
    lab.runs = [runHeader({ id: "1-2" }), runHeader({ id: "1-1", plan_rules: 2, build: "older" })];
    lab.comparisons.set("1-1 1-2", runComparison({ turns: { value: 1.27, margin: 0.41 }, change }));
    await openPage("/bots?run=1-1&run=1-2");

    expect(await screen.findByRole("group", { name: "Difference" })).toHaveTextContent("1.3 turns later");
    expect(screen.getByText(/different versions of the program/)).toBeInTheDocument();
    expect(lab.requests).not.toContain("GET /solo/bots/compare?first=1-2&second=1-1");
  });
});

describe("BotTestingPage — a refused start", () => {
  async function refusedWith(body: unknown, status = 400) {
    lab.refusal = { status, body };
    await openPage();
    await waitFor(() => expect(runButton()).toBeEnabled());
    await user.click(runButton());
    return screen.findByRole("alert");
  }

  it("names the cards that aren't in the card list", async () => {
    const alert = await refusedWith({ type: "UnknownCards", cards: ["Sol Rign", "Lightnig Bolt"] });

    expect(alert).toHaveTextContent("These cards aren't in the card list.");
    expect(within(alert).getAllByRole("listitem").map((card) => card.textContent)).toEqual(["Sol Rign", "Lightnig Bolt"]);
    expect(runButton()).toBeEnabled();
  });

  it.each([
    [{ type: "UnplayableEvents", cards: ["Forest", "Island"] }, "These events can't be cast: Forest, Island."],
    [{ type: "NotACommanderDeck", reason: "Krenko can't be a commander" }, "This deck can't be played: Krenko can't be a commander"],
    [{ type: "Games" }, "Choose from 1 to 5,000 games."],
    [{ type: "Opponents" }, "Choose one, two or three opponents."],
    [{ type: "PlanRules" }, "A game plan can have up to 100 rules."],
    [{ type: "NoCardData", reason: "card-data.json: not found" }, "The program's card data is missing. Unzip the download again."],
    [{ type: "Weather" }, "The run didn't start. Try again."],
  ])("says why: %o", async (body, text) => {
    expect(await refusedWith(body)).toHaveTextContent(text);
  });

  it("drops the reason with the deck it was about", async () => {
    saveDeck("Elves", [{ name: "Forest", count: 99 }]);
    await refusedWith({ type: "NotACommanderDeck", reason: "60 cards" });

    act(() => deckPicker.props?.onSelectDeck?.("Elves"));

    expect(await screen.findByRole("heading", { name: "Elves" })).toBeInTheDocument();
    expect(screen.queryByText(/60 cards/)).toBeNull();
  });

  it("drops the reason when the settings are changed", async () => {
    await refusedWith({ type: "UnplayableEvents", cards: ["Forest"] });
    await user.click(screen.getByRole("button", { name: "Add event" }));
    expect(screen.queryByText(/can't be cast: Forest/)).toBeNull();

    lab.refusal = { status: 400, body: { type: "Opponents" } };
    await waitFor(() => expect(runButton()).toBeEnabled());
    await user.click(runButton());
    await screen.findByText("Choose one, two or three opponents.");
    await user.click(screen.getByRole("radio", { name: "2" }));
    expect(screen.queryByText("Choose one, two or three opponents.")).toBeNull();
  });

  it("shows the run that another tab has started in the meantime", async () => {
    await openPage();
    await waitFor(() => expect(runButton()).toBeEnabled());
    lab.runs = [runHeader({ state: "Running", finished: 12 })];
    await user.click(runButton());

    expect(await screen.findByRole("alert")).toHaveTextContent("Another run is going on.");
    expect(await screen.findByText("Game 12 of 500")).toBeInTheDocument();

    // It is no reason any more once that run is over.
    lab.change(lab.runs[0].id, { finished: 500, state: "Done" });
    await pass(1.1);
    expect(ending()).toHaveTextContent("all 500 games are played");
    expect(screen.queryByText(/^Another run is going on/)).toBeNull();
    expect(runButton()).toBeEnabled();

    // Nor when it is gone altogether.
    await user.click(screen.getByRole("button", { name: /^Delete Goblins, / }));
    await user.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Delete" }));
    await waitFor(() => expect(screen.queryByRole("list", { name: "Earlier runs" })).toBeNull());
    expect(screen.queryByText(/^Another run is going on/)).toBeNull();
  });
});

describe("BotTestingPage — a run that goes on", () => {
  it("shows how far it is and how long it takes, once a second", async () => {
    await openPage();
    const bar = await startRun();
    expect(screen.getByText("Game 0 of 500")).toBeInTheDocument();
    expect(screen.getByText("You can close this page. Keep the black window open.")).toBeInTheDocument();

    lab.change(lab.runs[0].id, { finished: 137, seconds_left: 170 });
    await pass(1.1);

    expect(screen.getByText("Game 137 of 500")).toBeInTheDocument();
    expect(screen.getByText("About 3 minutes left")).toBeInTheDocument();
    expect(bar).toHaveAttribute("aria-valuenow", "137");
    expect(bar).toHaveAttribute("aria-valuemax", "500");
  });

  it("says that the cards are being read, before the first game", async () => {
    lab.runs = [runHeader({ state: "LoadingCards", finished: 0, typical_win: null })];
    await openPage();

    expect(screen.getByText("Reading the cards…")).toBeInTheDocument();
    expect(screen.queryByText(/^Game 0/)).toBeNull();
    expect(screen.queryByRole("list", { name: "Earlier runs" })).toBeNull();
    expect(runButton()).toBeDisabled();

    lab.change(lab.runs[0].id, { state: "Running", finished: 1 });
    await pass(1.1);
    expect(screen.getByText("Game 1 of 500")).toBeInTheDocument();
  });

  it("shows a new run while the program still reads the cards for it", async () => {
    lab.holdCards();
    await openPage();
    await waitFor(() => expect(runButton()).toBeEnabled());
    await user.click(runButton());
    await pass(1.1);

    expect(screen.getByText("Reading the cards…")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Stop" })).toBeEnabled();
    expect(runButton()).toBeDisabled();

    lab.cardsRead();
    await pass(0.1);
    expect(screen.getByText("Game 0 of 500")).toBeInTheDocument();
    expect(document.activeElement).toHaveTextContent("Goblins");
  });

  it("takes a new run away again when the cards show that it can't be played", async () => {
    lab.holdCards();
    lab.refusal = { status: 400, body: { type: "NotACommanderDeck", reason: "60 cards" } };
    await openPage();
    await waitFor(() => expect(runButton()).toBeEnabled());
    await user.click(runButton());
    await pass(1.1);
    expect(screen.getByRole("progressbar")).toBeInTheDocument();

    lab.cardsRead();
    await pass(0.1);
    expect(screen.queryByRole("progressbar")).toBeNull();
    expect(screen.getByRole("alert")).toHaveTextContent("This deck can't be played: 60 cards");
    expect(ending()).toBeEmptyDOMElement();
    expect(runButton()).toBeEnabled();
  });

  it("can be stopped while the cards are read", async () => {
    lab.holdCards();
    await openPage();
    await waitFor(() => expect(runButton()).toBeEnabled());
    await user.click(runButton());
    await pass(1.1);
    await user.click(screen.getByRole("button", { name: "Stop" }));
    expect(await screen.findByText("Goblins: stopped after 0 of 500 games.")).toBeInTheDocument();

    lab.cardsRead();
    await pass(1.1);
    expect(screen.queryByRole("progressbar")).toBeNull();
    expect(ending()).toHaveTextContent("Goblins: stopped after 0 of 500 games.");
    expect(screen.queryByRole("alert")).toBeNull();
    expect(runButton()).toBeEnabled();
  });

  it("leaves the keyboard where the player has gone while the cards were read", async () => {
    lab.holdCards();
    await openPage();
    await waitFor(() => expect(runButton()).toBeEnabled());
    await user.click(runButton());
    await pass(1.1);
    screen.getByRole("button", { name: "Stop" }).focus();

    lab.cardsRead();
    await pass(0.1);
    expect(screen.getByText("Game 0 of 500")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Stop" })).toHaveFocus();
  });

  it("moves the keyboard to the new run, but never onto Stop", async () => {
    await openPage();
    await startRun();

    expect(document.activeElement).toHaveTextContent("Goblins");
    expect(document.activeElement?.tagName).not.toBe("BUTTON");
  });

  it("takes the keyboard only once, not again after a lost answer", async () => {
    await openPage();
    await startRun();
    const games = screen.getByRole("spinbutton", { name: "Games" });
    games.focus();
    lab.closed = true;
    await pass(1.1);
    lab.closed = false;
    await pass(1.1);

    expect(screen.getByRole("progressbar")).toBeInTheDocument();
    expect(games).toHaveFocus();
  });

  it("starts no second one beside it, and says so", async () => {
    await openPage();
    await startRun();

    expect(runButton()).toBeDisabled();
    expect(screen.getByText(/^Only one run at a time/)).toBeInTheDocument();
  });

  it("is still there when the page is opened again", async () => {
    lab.runs = [runHeader({ state: "Running", finished: 60 })];
    await openPage();

    expect(screen.getByText("Game 60 of 500")).toBeInTheDocument();
    expect(document.activeElement).toBe(document.body);
  });

  it("stops when told to, and keeps the finished games", async () => {
    await openPage();
    await startRun();
    lab.change(lab.runs[0].id, { finished: 137 });
    await pass(1.1);
    await user.click(screen.getByRole("button", { name: "Stop" }));

    expect(await screen.findByText("Goblins: stopped after 137 of 500 games.")).toBeInTheDocument();
    expect(screen.queryByRole("progressbar")).toBeNull();
    expect(screen.getByRole("list", { name: "Earlier runs" })).toHaveTextContent("137 of 500 games (stopped)");
    expect(runButton()).toBeEnabled();
  });

  it("offers no results when it was stopped before a game had finished", async () => {
    await openPage();
    await startRun();
    await user.click(screen.getByRole("button", { name: "Stop" }));

    expect(await screen.findByText("Goblins: stopped after 0 of 500 games.")).toBeInTheDocument();
    expect(screen.queryByRole("link", { name: "See the results" })).toBeNull();
  });

  it("is announced when it ends, and not at every step", async () => {
    await openPage();
    await startRun();
    const { id } = lab.runs[0];
    const announced = ending();
    lab.change(id, { finished: 250 });
    await pass(1.1);
    expect(announced).toBeEmptyDOMElement();

    lab.change(id, { finished: 500, state: "Done", typical_win: 7 });
    await pass(1.1);

    expect(announced).toHaveTextContent("Goblins: all 500 games are played.");
    await user.click(screen.getByRole("link", { name: "See the results" }));
    expect(screen.getByTestId("address")).toHaveTextContent(`/bots?run=${id}`);
  });

  it("is asked about only while it goes on and the page can be seen", async () => {
    await openPage();
    await pass(5);
    const asked = () => lab.requests.length;
    const before = asked();
    await pass(5);
    expect(asked()).toBe(before);

    await startRun();
    const started = asked();
    await pass(5);
    expect(asked()).toBeGreaterThan(started + 3);
    expect(asked()).toBeLessThan(started + 7);

    setVisibility("hidden");
    await pass(1);
    const hidden = asked();
    await pass(5);
    expect(asked()).toBe(hidden);

    lab.change(lab.runs[0].id, { finished: 400 });
    setVisibility("visible");
    expect(await screen.findByText("Game 400 of 500")).toBeInTheDocument();
  });
});

describe("BotTestingPage — the black window", () => {
  it("says that it is closed, and goes on by itself when it is back", async () => {
    await openPage();
    await startRun();
    lab.change(lab.runs[0].id, { finished: 137 });
    await pass(1.1);

    lab.closed = true;
    await pass(1.1);
    expect(screen.getByRole("alert")).toHaveTextContent(CLOSED);
    expect(screen.queryByRole("progressbar")).toBeNull();
    expect(runButton()).toBeDisabled();

    // The program marks the run it finds unfinished as stopped.
    lab.closed = false;
    lab.change(lab.runs[0].id, { state: "Stopped" });
    await pass(1.1);
    expect(screen.queryByText(CLOSED)).toBeNull();
    expect(ending()).toHaveTextContent("Goblins: stopped after 137 of 500 games.");
    expect(runButton()).toBeEnabled();
  });

  it("is noticed at Run, too", async () => {
    await openPage();
    await waitFor(() => expect(runButton()).toBeEnabled());
    lab.closed = true;
    await user.click(runButton());

    expect(await screen.findByText(CLOSED)).toBeInTheDocument();
    lab.closed = false;
    await pass(1.1);
    expect(screen.queryByText(CLOSED)).toBeNull();
    expect(runButton()).toBeEnabled();
  });

  it("isn't called closed when it only doesn't answer", async () => {
    await openPage();
    await startRun();
    lab.silent = true;
    await pass(17);

    expect(screen.getByRole("alert")).toHaveTextContent(
      "The program doesn't answer. Close the black window and start start.bat again.",
    );
    lab.silent = false;
    await pass(17);
    expect(screen.getByRole("progressbar")).toBeInTheDocument();
  });

  it("isn't blamed when the app comes from somewhere else", async () => {
    vi.stubGlobal("fetch", async () => new Response("<!doctype html>"));
    await openPage();

    expect(await screen.findByText(/^Bot Testing needs the program on your computer/)).toBeInTheDocument();
    expect(screen.queryByText(CLOSED)).toBeNull();
    expect(screen.queryByRole("button", { name: "Run" })).toBeNull();
  });
});

describe("BotTestingPage — earlier runs", () => {
  const PLAIN = runHeader({ id: "20261224-090000-01", started: "2026-12-24T09:00:00Z" });
  const WIPED = runHeader({
    id: "20261225-101500-01", typical_win: null, events: [{ after_turn: 5, card: "Wrath of God", aim: "BestTarget" }],
  });
  const rows = () => within(screen.getByRole("list", { name: "Earlier runs" })).getAllByRole("listitem");

  beforeEach(() => {
    lab.runs = [WIPED, PLAIN];
  });

  it("asks before it deletes one", async () => {
    await openPage();
    await user.click(within(rows()[1]).getByRole("button", { name: /^Delete/ }));
    const question = await screen.findByRole("alertdialog", { name: "Delete this run?" });
    expect(question).toHaveTextContent("Goblins");
    await user.click(within(question).getByRole("button", { name: "Cancel" }));
    expect(lab.runs).toHaveLength(2);

    await user.click(within(rows()[1]).getByRole("button", { name: /^Delete/ }));
    await user.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Delete" }));

    await waitFor(() => expect(rows()).toHaveLength(1));
    expect(lab.runs).toEqual([WIPED]);
  });

  it("opens one, and comes back to the list", async () => {
    await openPage();
    await user.click(within(rows()[0]).getByRole("link", { name: /^Open/ }));

    expect(screen.getByTestId("address")).toHaveTextContent("/bots?run=20261225-101500-01");
    expect(await screen.findByRole("heading", { name: "Goblins" })).toBeInTheDocument();
    expect(screen.getByRole("group", { name: "Won by turn 20" })).toHaveTextContent("97 of 500");
    expect(screen.getByText("After your turn 5: Wrath of God")).toBeInTheDocument();
    expect(screen.queryByRole("list", { name: "Earlier runs" })).toBeNull();

    await user.click(screen.getByRole("link", { name: "Back" }));
    expect(rows()).toHaveLength(2);
  });

  it("opens two to compare, the older one first", async () => {
    lab.comparisons.set("20261224-090000-01 20261225-101500-01", runComparison({ games: 500 }));
    await openPage();
    const [newer, older] = rows().map((row) => within(row).getByRole("checkbox"));
    await user.click(newer);
    await user.click(older);
    await user.click(screen.getByRole("button", { name: "Compare" }));

    expect(screen.getByTestId("address")).toHaveTextContent("/bots?run=20261224-090000-01&run=20261225-101500-01");
    expect(await screen.findByRole("group", { name: "What Wrath of God after turn 5 costs" })).toHaveTextContent("1.7 turns");
    expect(lab.requests).toContain("GET /solo/bots/compare?first=20261224-090000-01&second=20261225-101500-01");
  });

  it("says what an event costs also when the run with it is the older one", async () => {
    const [older, newer] = [{ ...WIPED, id: "1-1" }, { ...PLAIN, id: "1-2" }];
    lab.runs = [newer, older];
    lab.comparisons.set("1-1 1-2", runComparison({ turns: { value: -1.71, margin: 0.66 }, change: { events: "Removed" } }));
    lab.comparisons.set("1-2 1-1", runComparison());
    await openPage("/bots?run=1-1&run=1-2");

    expect(await screen.findByRole("group", { name: "What Wrath of God after turn 5 costs" })).toHaveTextContent("1.7 turns");
    const key = within(screen.getByRole("list", { name: "The two runs" })).getAllByRole("listitem");
    expect(key.map((run) => run.textContent)).toEqual([
      expect.stringMatching(/^No events/), expect.stringMatching(/^Wrath of God after turn 5/),
    ]);
  });

  it.each<[Partial<RunChange>, RegExp]>([
    [{ cards_in: ["Goblin Guide"] }, /^No events.*In: Goblin Guide/],
    [{ commanders: "Different" }, /^No events.*The commander changed\./],
  ])("leaves the older run first when the deck was changed too: %j", async (change, second) => {
    const [older, newer] = [{ ...WIPED, id: "1-1" }, { ...PLAIN, id: "1-2" }];
    lab.runs = [newer, older];
    lab.comparisons.set("1-1 1-2", runComparison({ change: { events: "Removed", ...change } }));
    await openPage("/bots?run=1-1&run=1-2");

    expect(await screen.findByRole("group", { name: "Difference" })).toBeInTheDocument();
    expect(lab.requests).not.toContain("GET /solo/bots/compare?first=1-2&second=1-1");
    expect(within(screen.getByRole("list", { name: "The two runs" })).getAllByRole("listitem")[1]).toHaveTextContent(second);
  });

  it("moves the keyboard to what was opened, and back to the list", async () => {
    await openPage();
    await user.click(within(rows()[0]).getByRole("link", { name: /^Open/ }));
    expect(await screen.findByRole("heading", { name: "Goblins" })).toHaveFocus();

    await user.click(screen.getByRole("link", { name: "Back" }));
    expect(screen.getByRole("heading", { name: "Earlier runs" })).toHaveFocus();
  });

  it("comes back from a game to its place in the list", async () => {
    for (const { id } of [PLAIN, WIPED]) lab.results.set(id, { summary: SUMMARY, games: runGames(400) });
    const scrolled = vi.spyOn(Element.prototype, "scrollIntoView").mockImplementation(() => {});
    await openPage(`/bots?run=${PLAIN.id}&run=${WIPED.id}`, { place: { run: WIPED.id, game: 151, filter: "won" } });

    const game = await screen.findByRole("link", { name: "Watch game 151" });
    expect(game).toHaveFocus();
    expect(game).toHaveAttribute("href", `/replay?run=${WIPED.id}&game=151`);
    expect(scrolled).toHaveBeenCalledOnce();
    expect(screen.getByRole("radio", { name: /^Won/ })).toBeChecked();
    const details = within(screen.getByRole("radiogroup", { name: "Details of" }));
    expect(details.getByRole("radio", { name: "Wrath of God after turn 5" })).toBeChecked();

    // Only once: whoever looks at the other run and back isn't taken there again.
    await user.click(details.getByRole("radio", { name: "No events" }));
    await user.click(details.getByRole("radio", { name: "Wrath of God after turn 5" }));
    expect(scrolled).toHaveBeenCalledOnce();
    expect(screen.getByRole("radio", { name: /^All/ })).toBeChecked();
  });

  it("leaves the keyboard alone when a run is opened by its address", async () => {
    await openPage(`/bots?run=${PLAIN.id}`);
    expect(await screen.findByRole("heading", { name: "Goblins" })).toBeInTheDocument();
    expect(document.body).toHaveFocus();
  });

  it("shows the results of a run while it goes on, and its last ones when it ends", async () => {
    const id = "20261225-120000-1";
    lab.runs = [runHeader({ id, state: "Running", finished: 60, typical_win: 11 })];
    lab.results.set(id, { summary: { ...SUMMARY, won: 58 }, games: runGames(60) });
    await openPage(`/bots?run=${id}`);
    const won = () => screen.getByRole("group", { name: "Won by turn 20" });
    await waitFor(() => expect(won()).toHaveTextContent("58 of 60"));
    expect(screen.getByText("So far")).toBeInTheDocument();
    expect(screen.getByRole("progressbar")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Show all turns" }));

    lab.change(id, { finished: 200 });
    lab.results.set(id, { summary: { ...SUMMARY, won: 190 }, games: runGames(200) });
    // The first one is the progress above.
    const [, heading] = screen.getAllByRole("heading", { name: "Goblins", level: 2 });
    await pass(3.1);
    expect(won()).toHaveTextContent("190 of 200");

    lab.change(id, { finished: 500, state: "Done" });
    lab.results.set(id, { summary: { ...SUMMARY, won: 481 }, games: runGames(500) });
    await pass(1.5);
    expect(won()).toHaveTextContent("481 of 500");
    expect(screen.queryByText("So far")).toBeNull();
    // The page was filled in, not built anew: what the player has opened is still open.
    expect(screen.getByRole("button", { name: "Hide the turns" })).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "Goblins", level: 2 })).toBe(heading);
    expect(screen.queryByRole("link", { name: "See the results" })).toBeNull();

    const asked = lab.requests.length;
    await pass(10);
    expect(lab.requests).toHaveLength(asked);
  });

  it("keeps the results on the screen while the window is closed, and reads them when it is back", async () => {
    lab.runs = [];
    await openPage(`/bots?run=${PLAIN.id}`);
    expect(await screen.findByText("This run isn't there any more.")).toBeInTheDocument();
    cleanup();

    lab.runs = [PLAIN];
    lab.closed = true;
    await openPage(`/bots?run=${PLAIN.id}`);
    expect(screen.getByRole("alert")).toHaveTextContent(CLOSED);
    expect(screen.queryByText("This run isn't there any more.")).toBeNull();
    lab.closed = false;
    await pass(1.5);
    expect(await screen.findByRole("group", { name: "Typical win" })).toHaveTextContent("Turn 7");
  });

  /** Whether the program fails at the results of a run, and at nothing else. */
  function failsAtResults(): { now: boolean } {
    const failure = { now: true };
    vi.stubGlobal("fetch", async (path: string, init?: RequestInit) =>
      failure.now && path.includes("/runs/") ? new Response(null, { status: 500 }) : lab.fetch(path, init));
    return failure;
  }

  it("says when the results can't be read, and tries again on request", async () => {
    const failure = failsAtResults();
    await openPage(`/bots?run=${PLAIN.id}`);
    expect(await screen.findByRole("alert")).toHaveTextContent("The results couldn't be read.");

    failure.now = false;
    await user.click(screen.getByRole("button", { name: "Try again" }));
    expect(await screen.findByRole("group", { name: "Typical win" })).toHaveTextContent("Turn 7");
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("keeps the results of a going run, and what is open in them, when one reading fails", async () => {
    const id = "20261225-120000-01";
    lab.runs = [runHeader({ id, state: "Running", finished: 60, typical_win: 11 })];
    await openPage(`/bots?run=${id}`);
    await user.click(await screen.findByRole("button", { name: "Show all turns" }));

    const failure = failsAtResults();
    await pass(3.1);
    expect(screen.getByRole("button", { name: "Hide the turns" })).toBeInTheDocument();
    expect(screen.queryByRole("alert")).toBeNull();

    failure.now = false;
    lab.change(id, { finished: 200 });
    await pass(3.1);
    expect(screen.getByRole("group", { name: "Won by turn 20" })).toHaveTextContent("97 of 200");
    expect(screen.getByRole("button", { name: "Hide the turns" })).toBeInTheDocument();
  });

  it("says so when a run has ended and its last results can't be read", async () => {
    const id = "20261225-120000-01";
    lab.runs = [runHeader({ id, state: "Running", finished: 480 })];
    await openPage(`/bots?run=${id}`);
    const won = () => screen.getByRole("group", { name: "Won by turn 20" });
    await waitFor(() => expect(won()).toHaveTextContent("97 of 480"));

    const failure = failsAtResults();
    lab.change(id, { finished: 500, state: "Done" });
    await pass(1.5);
    expect(await screen.findByRole("alert")).toHaveTextContent("The results couldn't be read.");
    expect(won()).toHaveTextContent("97 of 480");

    failure.now = false;
    await user.click(screen.getByRole("button", { name: "Try again" }));
    await waitFor(() => expect(won()).toHaveTextContent("97 of 500"));
    expect(screen.queryByRole("alert")).toBeNull();
    expect(screen.queryByText("So far")).toBeNull();
  });

  it("says when the runs can't be read, also for one that is opened", async () => {
    vi.stubGlobal("fetch", async (path: string, init?: RequestInit) =>
      path.endsWith("/runs") ? new Response(null, { status: 500 }) : lab.fetch(path, init));
    await openPage(`/bots?run=${PLAIN.id}`);

    expect(screen.getByRole("alert")).toHaveTextContent("The earlier runs couldn't be read.");
  });

  it("says so when this version can't read the run in the address, or one of two", async () => {
    lab.runs = [PLAIN, UNREADABLE];
    for (const address of [`/bots?run=${UNREADABLE.id}`, `/bots?run=${UNREADABLE.id}&run=${PLAIN.id}`]) {
      await openPage(address);
      expect(await screen.findByText("This version can't read this run.")).toBeInTheDocument();
      expect(screen.queryByRole("button", { name: "Try again" })).toBeNull();
      expect(screen.getByRole("link", { name: "Back" })).toBeInTheDocument();
      cleanup();
    }
  });

  it("says so when the run in the address is gone", async () => {
    await openPage("/bots?run=20200101-000000-1");

    expect(await screen.findByText("This run isn't there any more.")).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Back" })).toBeInTheDocument();
  });
});
