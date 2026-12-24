import { cleanup, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { EventAim, EventCardCheck, EventTiming } from "../../../adapter/types";
import { MAX_SOLO_EVENTS, saveSoloEvents, toScheduledEvents, type SoloEvent } from "../../../services/soloEvents";
import { SoloPracticePanel } from "../SoloPracticePanel";

/** Has every card but "Rath of God", and cannot play "Temporal Aperture" properly. */
const engine = vi.hoisted(() => ({
  query: vi.fn(async (_query: string, name: string, _aim: EventAim, timing: EventTiming): Promise<EventCardCheck> => {
    if (timing === "InResponse") return name === "Counterspell" ? "Ready" : "CannotAnswerSpells";
    switch (name) {
      case "Rath of God":
        return "Unknown";
      case "Bojuka Bog":
        return "CannotBeCast";
      case "Counterspell":
        return "OnlyAnswersSpells";
      case "Temporal Aperture":
        return "MayPlayWrongly";
      case "Lost Answer":
        throw new Error("engine lost");
      default:
        return "Ready";
    }
  }),
}));
vi.mock("../../../adapter/wasm-adapter", () => ({ getSharedAdapter: () => engine }));
vi.mock("../../../services/cardNames", () => ({
  getCardNames: async () => ["Path to Exile", "Swords to Plowshares", "Wrath of God"],
}));

const WIPE: SoloEvent = { kind: "boardWipe", afterTurn: 5, card: "Wrath of God" };

function renderPanel() {
  const onStart = vi.fn();
  render(
    <SoloPracticePanel
      deckName="Goblins"
      deckProblem={null}
      cardCheck={{ status: "checked", unknownCards: [], unsupportedCards: [] }}
      setupError={null}
      startingLife={40}
      loading={false}
      onEditDeck={vi.fn()}
      onStart={onStart}
    />,
  );
  return { onStart };
}

const list = () => within(screen.getByRole("list", { name: "Events (optional)" }));
const rows = () => screen.queryAllByRole("listitem");
const turnOf = (row: HTMLElement) => within(row).getByRole("spinbutton", { name: "After my turn" });
const kindOf = (row: HTMLElement) => within(row).getByRole("button", { name: "What happens" });
const cardOf = (row: HTMLElement) => within(row).getByRole("textbox", { name: "Card" });
const addEvent = () => userEvent.click(screen.getByRole("button", { name: "Add event" }));
const start = () => screen.getAllByRole("button").at(-1)!;

async function chooseKind(row: HTMLElement, kind: string) {
  await userEvent.click(kindOf(row));
  await userEvent.click(screen.getByRole("option", { name: kind }));
}

async function nameCard(row: HTMLElement, card: string) {
  await userEvent.clear(cardOf(row));
  if (card) await userEvent.type(cardOf(row), card);
}

beforeEach(() => {
  localStorage.clear();
  engine.query.mockClear();
});

afterEach(cleanup);

describe("the events on the solo setup page", () => {
  it("are optional: without one there is no row, no question to the engine, and a plain start", async () => {
    const { onStart } = renderPanel();

    expect(screen.getByText("Events (optional)")).toBeInTheDocument();
    expect(rows()).toHaveLength(0);
    expect(start()).toHaveTextContent("Start Practice");
    await userEvent.click(start());

    expect(onStart).toHaveBeenCalledExactlyOnceWith(1, []);
    expect(engine.query).not.toHaveBeenCalled();
  });

  it("says what an event does", () => {
    renderPanel();

    expect(screen.getByText(
      "The next opponent casts the card on its turn. If there is nothing to target, it tries again each turn. It never uses the card's other abilities. A counterspell is cast in answer to your spell instead; with turn 0, from the start of the game.",
    )).toBeInTheDocument();
  });

  it("start as a board wipe after turn 5", async () => {
    const { onStart } = renderPanel();
    await addEvent();

    expect(turnOf(rows()[0])).toHaveValue(5);
    expect(kindOf(rows()[0])).toHaveTextContent("Board wipe");
    expect(cardOf(rows()[0])).toHaveValue("Wrath of God");
    await waitFor(() => expect(start()).toBeEnabled());
    await userEvent.click(start());

    expect(onStart).toHaveBeenCalledExactlyOnceWith(1, [WIPE]);
  });

  it("offers six things that can happen, and fills in the card of each", async () => {
    renderPanel();
    await addEvent();

    await userEvent.click(kindOf(rows()[0]));
    expect(screen.getAllByRole("option").map((option) => option.textContent)).toEqual([
      "Board wipe",
      "Remove my commander",
      "Destroy an artifact or enchantment",
      "Counter my commander",
      "Counter my next spell",
      "Something else",
    ]);
    await userEvent.click(screen.getByRole("option", { name: "Remove my commander" }));
    expect(cardOf(rows()[0])).toHaveValue("Swords to Plowshares");

    await chooseKind(rows()[0], "Destroy an artifact or enchantment");
    expect(cardOf(rows()[0])).toHaveValue("Naturalize");

    for (const counter of ["Counter my commander", "Counter my next spell"]) {
      await chooseKind(rows()[0], "Board wipe");
      await chooseKind(rows()[0], counter);
      expect(cardOf(rows()[0])).toHaveValue("Counterspell");
    }

    await chooseKind(rows()[0], "Something else");
    expect(cardOf(rows()[0])).toHaveValue("");
  });

  it("keep the commander as their target when the card is changed", async () => {
    const { onStart } = renderPanel();
    await addEvent();
    await chooseKind(rows()[0], "Remove my commander");
    await nameCard(rows()[0], "Path to Exile");

    expect(kindOf(rows()[0])).toHaveTextContent("Remove my commander");
    await waitFor(() => expect(start()).toBeEnabled());
    await userEvent.click(start());

    const [, events] = onStart.mock.calls[0] as [number, SoloEvent[]];
    expect(toScheduledEvents(events)).toEqual([{ after_turn: 5, card: "Path to Exile", aim: "Commander" }]);
  });

  it("find a card from a part of its name", async () => {
    renderPanel();
    await addEvent();
    await nameCard(rows()[0], "path");
    await userEvent.click(await within(rows()[0]).findByRole("button", { name: "Path to Exile" }));

    expect(cardOf(rows()[0])).toHaveValue("Path to Exile");
  });

  it("take a turn from 1 to 99", async () => {
    const { onStart } = renderPanel();
    await addEvent();
    await userEvent.clear(turnOf(rows()[0]));
    await userEvent.type(turnOf(rows()[0]), "12");
    await waitFor(() => expect(start()).toBeEnabled());
    await userEvent.click(start());
    expect(onStart).toHaveBeenLastCalledWith(1, [{ ...WIPE, afterTurn: 12 }]);

    for (const refused of ["0", "100"]) {
      await userEvent.clear(turnOf(rows()[0]));
      await userEvent.type(turnOf(rows()[0]), refused);
      await userEvent.tab();
      expect(turnOf(rows()[0])).not.toHaveValue(Number(refused));
    }
  });

  it("take turn 0 only where the card answers a spell", async () => {
    const { onStart } = renderPanel();
    await addEvent();
    await chooseKind(rows()[0], "Counter my commander");
    expect(turnOf(rows()[0])).toHaveValue(5);
    await userEvent.clear(turnOf(rows()[0]));
    await userEvent.type(turnOf(rows()[0]), "0");
    await userEvent.tab();
    expect(turnOf(rows()[0])).toHaveValue(0);
    await waitFor(() => expect(start()).toBeEnabled());
    await userEvent.click(start());
    expect(onStart).toHaveBeenLastCalledWith(1, [{ kind: "counterCommander", afterTurn: 0, card: "Counterspell" }]);

    await chooseKind(rows()[0], "Counter my next spell");
    expect(turnOf(rows()[0])).toHaveValue(0);
    await chooseKind(rows()[0], "Board wipe");
    expect(turnOf(rows()[0])).toHaveValue(1);
  });

  it("are removed one at a time", async () => {
    saveSoloEvents([WIPE, { kind: "removeCommander", afterTurn: 4, card: "Swords to Plowshares" }]);
    renderPanel();
    expect(list().getAllByRole("listitem")).toHaveLength(2);

    await userEvent.click(within(rows()[0]).getByRole("button", { name: "Remove event" }));

    expect(rows()).toHaveLength(1);
    expect(cardOf(rows()[0])).toHaveValue("Swords to Plowshares");
    expect(turnOf(rows()[0])).toHaveValue(4);
  });

  it("stop at the most a game takes", async () => {
    saveSoloEvents(Array.from({ length: MAX_SOLO_EVENTS - 1 }, () => WIPE));
    renderPanel();
    expect(MAX_SOLO_EVENTS).toBe(20);

    await addEvent();

    expect(rows()).toHaveLength(20);
    expect(screen.getByRole("button", { name: "Add event" })).toBeDisabled();
  });

  it("come back after a reload", async () => {
    renderPanel();
    await addEvent();
    await addEvent();
    await chooseKind(rows()[1], "Remove my commander");
    await userEvent.click(within(rows()[0]).getByRole("button", { name: "Remove event" }));
    cleanup();

    renderPanel();

    expect(rows()).toHaveLength(1);
    expect(kindOf(rows()[0])).toHaveTextContent("Remove my commander");
    expect(cardOf(rows()[0])).toHaveValue("Swords to Plowshares");
  });
});

describe("the check of an event's card", () => {
  async function startWith(card: string) {
    saveSoloEvents([WIPE, { ...WIPE, card }]);
    const { onStart } = renderPanel();
    await waitFor(() => expect(start()).not.toHaveTextContent("Checking cards…"));
    return { onStart };
  }

  it.each([
    ["Rath of God", "No card has this name."],
    ["Bojuka Bog", "This card can't be cast, so it can't be an event."],
    ["Counterspell", "This card only answers a spell. Choose “Counter my next spell” for it."],
    ["", "Name a card."],
  ])("stops the start and says why on the row: %s", async (card, message) => {
    const { onStart } = await startWith(card);

    expect(within(rows()[1]).getByText(message)).toBeInTheDocument();
    expect(cardOf(rows()[1])).toHaveAccessibleDescription(message);
    expect(cardOf(rows()[0])).not.toHaveAccessibleDescription();
    expect(start()).toBeDisabled();
    expect(start()).toHaveTextContent("Start Practice");
    await userEvent.click(start());
    expect(onStart).not.toHaveBeenCalled();
  });

  it("stops the start where the card is to answer a spell and can't", async () => {
    saveSoloEvents([{ kind: "counterCommander", afterTurn: 0, card: "Counterspell" }]);
    renderPanel();
    await waitFor(() => expect(start()).toBeEnabled());
    expect(cardOf(rows()[0])).not.toHaveAccessibleDescription();

    await nameCard(rows()[0], "Wrath of God");

    expect(await within(rows()[0]).findByText("This card can't be used here to counter a spell.")).toBeInTheDocument();
    expect(cardOf(rows()[0])).toHaveAccessibleDescription("This card can't be used here to counter a spell.");
    expect(start()).toBeDisabled();
    expect(start()).toHaveTextContent("Start Practice");
  });

  it.each([
    ["Temporal Aperture", "This card may not work correctly."],
    ["Lost Answer", "This card couldn't be checked. It may not work correctly."],
  ])("warns and lets the player start anyway: %s", async (card, message) => {
    const { onStart } = await startWith(card);

    expect(within(rows()[1]).getByText(message)).toBeInTheDocument();
    expect(start()).toBeEnabled();
    expect(start()).toHaveTextContent("Play anyway");
    await userEvent.click(start());
    expect(onStart).toHaveBeenCalledExactlyOnceWith(1, [WIPE, { ...WIPE, card }]);
  });

  it("holds the start until the engine has answered", async () => {
    let answer!: (check: EventCardCheck) => void;
    engine.query.mockImplementationOnce(() => new Promise((resolve) => { answer = resolve; }));
    saveSoloEvents([WIPE]);
    renderPanel();

    expect(start()).toBeDisabled();
    expect(start()).toHaveTextContent("Checking cards…");
    await waitFor(() => expect(engine.query).toHaveBeenCalled());
    expect(start()).toBeDisabled();
    answer("Ready");
    await waitFor(() => expect(start()).toBeEnabled());
  });

  it("follows the name as it is corrected", async () => {
    await startWith("Rath of God");
    expect(start()).toBeDisabled();

    await nameCard(rows()[1], "Wrath of God");

    await waitFor(() => expect(start()).toBeEnabled());
    expect(screen.queryByText("No card has this name.")).toBeNull();
  });
});
