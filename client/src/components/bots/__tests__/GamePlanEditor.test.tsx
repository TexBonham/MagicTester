import { act, cleanup, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useMemo, useState } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";

import type { PlanKeeping } from "../../../hooks/useGamePlan";
import type { PlanChoices } from "../../../services/botRuns";
import type { GamePlan, PlanRule } from "../../../services/gamePlan";
import { GamePlanEditor, type PlanUse, type SuggestionOutcome } from "../GamePlanEditor";

afterEach(cleanup);

const CHOICES: PlanChoices = {
  cards: ["Fireball", "Goblin Guide", "Greed", "Krenko, Mob Boss", "Trumpet Blast"],
  subtypes: ["Elf", "Goblin"],
  missing: [],
};
const FIND: PlanRule = { type: "FindFirst", wanted: [{ type: "Card", name: "Krenko, Mob Boss" }, { type: "NewOfType", subtype: "Goblin" }] };
const BLAST: PlanRule = { type: "SaveUntil", card: "Trumpet Blast", until: { type: "ItWins" } };
const GREED: PlanRule = { type: "StopAtLife", card: "Greed", life: 10 };
const LIMIT = "A game plan can have up to 2 rules.";

interface Shown {
  rules?: PlanRule[];
  keeping?: PlanKeeping;
  loadChoices?: (rules: PlanRule[]) => Promise<PlanChoices>;
  suggest?: () => Promise<SuggestionOutcome>;
  maxRules?: number;
}

/** The box as the page has it: what the player changes comes back to it. */
function show({ rules = [], keeping = "withDeck", loadChoices = async () => CHOICES, suggest, maxRules = 100 }: Shown = {}) {
  const changes: GamePlan[] = [];
  const uses: PlanUse[] = [];
  function Page() {
    const [plan, setPlan] = useState<GamePlan>({ rules });
    const [use, setUse] = useState<PlanUse>("with");
    const gamePlan = useMemo(() => ({ deckName: "Red deck", plan, keeping }), [plan]);
    return (
      <GamePlanEditor
        gamePlan={gamePlan}
        use={use}
        turnLimit={20}
        maxRules={maxRules}
        answers
        onChange={(changed) => {
          changes.push(changed);
          setPlan(changed);
        }}
        onUse={(chosen) => {
          uses.push(chosen);
          setUse(chosen);
        }}
        loadChoices={loadChoices}
        suggest={suggest ?? (async () => ({ type: "Suggested", plan: { rules: [] } }))}
      />
    );
  }
  render(<Page />);
  return { changes, uses };
}

const box = () => screen.getByRole("region", { name: "Game plan" });
const rows = () => within(screen.getByRole("list", { name: "Rules of the game plan" })).getAllByRole("listitem").map((row) => row.textContent?.replace("↑×", ""));
const button = (name: string | RegExp) => screen.getByRole("button", { name });
const status = () => within(box()).getAllByRole("status")[0];

async function choose(select: string, option: string) {
  await userEvent.click(await screen.findByRole("button", { name: select }));
  await userEvent.click(screen.getByRole("option", { name: option }));
}

describe("GamePlanEditor — the rules in words", () => {
  it.each<[PlanRule, string]>([
    [FIND, "Find firstKrenko, Mob Boss, then a Goblin you don't have yet"],
    [{ type: "FindFirst", wanted: [{ type: "NewOfType", subtype: "Elf" }] }, "Find firstan Elf you don't have yet"],
    [{ type: "UseEveryTurn", card: "Krenko, Mob Boss" }, "Use every turnKrenko, Mob Boss"],
    [{ type: "PlayEarly", card: "Goblin Guide" }, "Play earlyGoblin Guide"],
    [BLAST, "Save untilTrumpet Blast, until it beats an opponent"],
    [{ type: "SaveUntil", card: "Fireball", until: { type: "XIsAtLeast", x: 10 } }, "Save untilFireball, until X is at least 10"],
    [{ type: "SaveUntil", card: "Trumpet Blast", until: { type: "Creatures", count: 1 } }, "Save untilTrumpet Blast, until you have 1 creature"],
    [{ type: "SaveUntil", card: "Trumpet Blast", until: { type: "Creatures", count: 5 } }, "Save untilTrumpet Blast, until you have 5 creatures"],
    [{ type: "SaveUntil", card: "Trumpet Blast", until: { type: "Turn", turn: 8 } }, "Save untilTrumpet Blast, until your turn 8"],
    [{ type: "SpareMana", card: "Fireball" }, "Spare manaFireball"],
    [GREED, "Stop at lifeGreed, at 10 life"],
    [{ type: "PlayLate", card: "Goblin Guide" } as unknown as PlanRule,
      "Unknown ruleThis version doesn't know this rule. Remove it, or run without the game plan."],
  ])("says %j", (rule, words) => {
    show({ rules: [rule] });
    expect(rows()).toEqual([words]);
  });

  it("names the deck, and offers no choice about a plan that isn't there", () => {
    show();
    expect(box()).toHaveTextContent("Red deck");
    expect(screen.queryByRole("list")).toBeNull();
    expect(screen.queryByRole("radio")).toBeNull();
  });

  // The program says what is missing; the page finds nothing out by itself.
  it("names what the program doesn't find in the deck, and asks again after each change", async () => {
    const dragon: PlanRule = { type: "PlayEarly", card: "Shivan Dragon" };
    const unknown = { type: "PlayLate", card: "Fireball" } as unknown as PlanRule;
    const loadChoices = vi.fn(async (rules: PlanRule[]) => ({
      ...CHOICES, missing: rules.map((rule) => (rule === dragon ? ["Shivan Dragon", "Zombie"] : [])),
    }));
    show({ rules: [unknown, GREED, dragon], loadChoices });
    const note = "Not in this deck: Shivan Dragon, Zombie. The bot skips it.";

    expect(await screen.findByText(note)).toBeInTheDocument();
    expect(rows()[2]).toBe(`Play earlyShivan Dragon${note}`);
    expect(loadChoices).toHaveBeenLastCalledWith([GREED, dragon]);

    await userEvent.click(button(/^Move up: Play early/));
    expect(rows()[1]).toBe(`Play earlyShivan Dragon${note}`);
    await waitFor(() => expect(loadChoices).toHaveBeenLastCalledWith([dragon, GREED]));
    expect(loadChoices).toHaveBeenCalledTimes(2);
  });

  it("asks the program nothing for a deck without a plan", async () => {
    const loadChoices = vi.fn(async () => CHOICES);
    show({ loadChoices });
    await act(async () => {});
    expect(loadChoices).not.toHaveBeenCalled();
    await userEvent.click(button("Add a rule"));
    expect(loadChoices).toHaveBeenCalledOnce();
  });
});

describe("GamePlanEditor — changing the rules", () => {
  it("moves a rule up, keeps the keyboard with it, and says once that the higher one wins", async () => {
    const { changes } = show({ rules: [FIND, BLAST, GREED] });
    button(/^Move up: Stop at life, Greed/).focus();
    await userEvent.keyboard("{Enter}");
    expect(changes.at(-1)?.rules).toEqual([FIND, GREED, BLAST]);
    expect(status()).toHaveTextContent(/^Now rule 2: Stop at life, Greed, at 10 life\. A rule higher in the list wins over a lower one\.$/);
    expect(button(/^Move up: Stop at life/)).toHaveFocus();

    await userEvent.keyboard("{Enter}");
    expect(changes.at(-1)?.rules).toEqual([GREED, FIND, BLAST]);
    expect(button(/^Move up: Stop at life/)).toHaveFocus();
    expect(button(/^Move up: Stop at life/)).toHaveAttribute("aria-disabled", "true");

    await userEvent.keyboard("{Enter}");
    expect(changes).toHaveLength(2);
    expect(screen.getAllByText(/^Now rule 1/)).toHaveLength(1);
  });

  it("removes a rule and goes on with the next one", async () => {
    const { changes } = show({ rules: [FIND, BLAST, GREED] });
    await userEvent.click(button(/^Remove: Save until/));
    expect(changes.at(-1)?.rules).toEqual([FIND, GREED]);
    expect(status()).toHaveTextContent("Removed: Save until, Trumpet Blast, until it beats an opponent.");
    expect(button(/^Remove: Stop at life/)).toHaveFocus();

    await userEvent.keyboard("{Enter}");
    expect(button(/^Remove: Find first/)).toHaveFocus();
    await userEvent.keyboard("{Enter}");
    expect(changes.at(-1)?.rules).toEqual([]);
    expect(button("Add a rule")).toHaveFocus();
    expect(screen.queryByRole("radio")).toBeNull();
  });

  it("says whether the next run uses the plan", async () => {
    const { uses } = show({ rules: [GREED] });
    expect(screen.getByRole("radio", { name: "With the game plan" })).toBeChecked();
    await userEvent.click(screen.getByRole("radio", { name: "Without it" }));
    expect(uses).toEqual(["without"]);
    expect(screen.getByRole("radio", { name: "Without it" })).toBeChecked();
  });

  it.each<[PlanKeeping, RegExp]>([
    ["feedDeck", /updated by a deck list.*until you close this tab/],
    ["noDeck", /isn't saved any more/],
    ["notSaved", /couldn't be saved with the deck/],
  ])("says where the plan of a deck is kept: %s", (keeping, words) => {
    show({ rules: [GREED], keeping });
    expect(status()).toHaveTextContent(words);
    cleanup();
    // There is nothing to keep yet.
    show({ keeping });
    expect(status()).toBeEmptyDOMElement();
  });
});

describe("GamePlanEditor — a new rule", () => {
  const add = async (kind: string) => {
    await userEvent.click(button("Add a rule"));
    expect(button("What the bot should do")).toHaveFocus();
    await choose("What the bot should do", kind);
  };
  const done = () => userEvent.click(button("Add"));

  it.each(["Use every turn", "Play early", "Spare mana"])("takes a card of the deck for “%s”", async (kind) => {
    const { changes } = show({ rules: [GREED] });
    await add(kind);
    expect(button("Add")).toBeDisabled();
    await userEvent.click(button("Card"));
    expect(screen.getAllByRole("option").map((option) => option.textContent)).toEqual(CHOICES.cards);
    await userEvent.type(screen.getByRole("textbox", { name: "Search" }), "krenko");
    await userEvent.click(screen.getByRole("option", { name: "Krenko, Mob Boss" }));
    await done();

    expect(changes.at(-1)?.rules).toEqual([GREED, { type: kind.replace(/ (.)/g, (_, letter: string) => letter.toUpperCase()), card: "Krenko, Mob Boss" }]);
    expect(status()).toHaveTextContent(`Added: ${kind}, Krenko, Mob Boss.`);
    expect(button("Add a rule")).toHaveFocus();
  });

  it("finds several cards and types in the order in which they were chosen", async () => {
    const { changes } = show();
    await add("Find first");
    await choose("Add a card or a type", "Elf");
    await choose("Add a card or a type", "Krenko, Mob Boss");
    await choose("Add a card or a type", "Goblin");
    await userEvent.click(button("Remove an Elf you don't have yet"));
    expect(button("Add a card or a type")).toHaveFocus();
    await done();

    expect(changes.at(-1)?.rules).toEqual([FIND]);
  });

  it("saves a card until its condition holds", async () => {
    const { changes } = show();
    await add("Save until");
    await choose("Card", "Fireball");
    expect(button("Until when")).toHaveTextContent("It beats an opponent");
    await choose("Until when", "X is at least");
    const x = screen.getByRole("spinbutton", { name: "X is at least" });
    expect(x).toHaveValue(10);
    await userEvent.clear(x);
    await userEvent.type(x, "12{Enter}");

    expect(changes.at(-1)?.rules).toEqual([{ type: "SaveUntil", card: "Fireball", until: { type: "XIsAtLeast", x: 12 } }]);
  });

  // Only a turn is sure to come.
  it("says that a card isn't saved forever, unless it waits for a turn", async () => {
    show();
    const note = /^If the bot could pay for this card in three of its turns and had nothing else to cast/;
    await add("Play early");
    expect(screen.queryByText(note)).toBeNull();
    await choose("What the bot should do", "Save until");
    for (const until of ["It beats an opponent", "X is at least", "I have this many creatures"]) {
      await choose("Until when", until);
      expect(screen.getByText(note)).toHaveTextContent(/, it casts it anyway\.$/);
    }
    await choose("Until when", "My turn");
    expect(screen.queryByText(note)).toBeNull();
  });

  it("says when spare mana is spent, and which mana isn't", async () => {
    show();
    await add("Spare mana");
    expect(screen.getByText(/^After its attack, the bot spends the mana that no card in hand can use/))
      .toHaveTextContent(/It doesn't spend mana that a card in play lets it keep\.$/);
  });

  it("waits for no turn that a game doesn't have", async () => {
    show();
    await add("Save until");
    await choose("Until when", "My turn");
    expect(screen.getByRole("spinbutton", { name: "My turn" })).toHaveAttribute("max", "20");
  });

  it("takes no number that isn't allowed for another one", async () => {
    const { changes } = show();
    await add("Save until");
    await choose("Card", "Trumpet Blast");
    await choose("Until when", "My turn");
    const turn = screen.getByRole("spinbutton", { name: "My turn" });
    for (const wrong of ["25", "0", "1.5"]) {
      await userEvent.clear(turn);
      await userEvent.type(turn, wrong);
      expect(turn).toBeInvalid();
      expect(turn).toHaveAccessibleDescription("From 1 to 20.");
      await userEvent.click(button("Add"));
      await userEvent.type(turn, "{Enter}");
      expect(changes).toEqual([]);
    }
    await userEvent.clear(turn);
    await userEvent.type(turn, "12");
    expect(turn).toBeValid();
    await done();
    expect(changes.at(-1)?.rules).toEqual([{ type: "SaveUntil", card: "Trumpet Blast", until: { type: "Turn", turn: 12 } }]);
  });

  it("stops at a life total", async () => {
    const { changes } = show();
    await add("Stop at life");
    await choose("Card", "Greed");
    await done();
    expect(changes.at(-1)?.rules).toEqual([GREED]);
  });

  it("isn't offered beyond the most that the program takes, and the box says so", async () => {
    const { changes } = show({ rules: [BLAST], maxRules: 2 });
    expect(screen.queryByText(LIMIT)).toBeNull();
    await add("Stop at life");
    await choose("Card", "Greed");
    await done();

    // The keyboard can still be on it, and hears why it does nothing.
    expect(button("Add a rule")).toHaveFocus();
    expect(button("Add a rule")).toHaveAttribute("aria-disabled", "true");
    expect(button("Add a rule")).toHaveAccessibleDescription(LIMIT);
    await userEvent.keyboard("{Enter}");
    expect(screen.queryByRole("button", { name: "What the bot should do" })).toBeNull();

    await userEvent.click(button(/^Remove: Stop at life/));
    expect(screen.queryByText(LIMIT)).toBeNull();
    await add("Play early");
    expect(changes.at(-1)?.rules).toEqual([BLAST]);
  });

  it("is given up without a trace", async () => {
    const { changes } = show();
    await add("Play early");
    await userEvent.click(button("Cancel"));
    expect(changes).toEqual([]);
    expect(button("Add a rule")).toHaveFocus();
  });

  it("says that the program reads the cards, and offers to try again when no answer comes", async () => {
    let answer = (_: PlanChoices | null) => {};
    const loadChoices = vi.fn(() => new Promise<PlanChoices>((resolve, reject) => {
      answer = (choices) => (choices ? resolve(choices) : reject(new Error("no answer")));
    }));
    show({ loadChoices });
    await add("Play early");
    expect(screen.getByText("Reading the cards of the deck…")).toBeInTheDocument();

    await act(async () => answer(null));
    expect(screen.getByRole("alert")).toHaveTextContent("The cards of the deck couldn't be read.");
    await userEvent.click(button("Try again"));
    await act(async () => answer(CHOICES));
    expect(button("Card")).toBeEnabled();
    expect(loadChoices).toHaveBeenCalledTimes(2);
  });
});

describe("GamePlanEditor — a suggestion", () => {
  const suggested = async (): Promise<SuggestionOutcome> => ({ type: "Suggested", plan: { rules: [FIND, GREED] } });

  it("fills an empty box, and says how much came", async () => {
    const { changes } = show({ suggest: suggested });
    await userEvent.click(button("Suggest a plan"));

    await waitFor(() => expect(changes).toEqual([{ rules: [FIND, GREED] }]));
    expect(status()).toHaveTextContent("2 rules suggested. Check them: you know your deck best.");
    expect(button("Suggest a plan")).toHaveFocus();
  });

  it("asks before it takes the place of the player's rules", async () => {
    const suggest = vi.fn(suggested);
    const { changes } = show({ rules: [BLAST], suggest });
    await userEvent.click(button("Suggest a plan"));
    const question = await screen.findByRole("alertdialog", { name: "Replace your rules?" });
    expect(question).toHaveTextContent("The suggestion takes the place of the 1 rule you have.");
    await userEvent.click(within(question).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
    expect(suggest).not.toHaveBeenCalled();

    await userEvent.click(button("Suggest a plan"));
    await userEvent.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Replace" }));
    await waitFor(() => expect(changes).toEqual([{ rules: [FIND, GREED] }]));
  });

  it("leaves the player's rules alone when there is nothing to suggest", async () => {
    const { changes } = show({ rules: [BLAST] });
    await userEvent.click(button("Suggest a plan"));
    await userEvent.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Replace" }));
    await waitFor(() => expect(status()).toHaveTextContent("The program has no suggestion for this deck."));
    expect(changes).toEqual([]);
  });

  it("locks the rules while the program thinks, and says why nothing came", async () => {
    let answer = (_: SuggestionOutcome) => {};
    const { changes } = show({ rules: [BLAST, GREED], suggest: () => new Promise((resolve) => { answer = resolve; }) });
    await userEvent.click(button("Suggest a plan"));
    await userEvent.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Replace" }));
    expect(status()).toHaveTextContent("Reading the deck…");
    expect(button(/^Remove: Save until/)).toBeDisabled();
    expect(button("Add a rule")).toBeDisabled();
    await userEvent.click(button(/^Move up: Stop at life/));
    expect(changes).toEqual([]);

    await act(async () => answer({ type: "Failed", reason: "This deck can't be played: 60 cards" }));
    expect(screen.getByRole("alert")).toHaveTextContent("This deck can't be played: 60 cards");
    expect(status()).toBeEmptyDOMElement();
    expect(button(/^Remove: Save until/)).toBeEnabled();
  });

  it("isn't put into another deck that was chosen meanwhile", async () => {
    let answer = (_: SuggestionOutcome) => {};
    const { changes } = show({ suggest: () => new Promise((resolve) => { answer = resolve; }) });
    await userEvent.click(button("Suggest a plan"));
    cleanup();
    await act(async () => answer({ type: "Suggested", plan: { rules: [GREED] } }));
    expect(changes).toEqual([]);
  });
});
