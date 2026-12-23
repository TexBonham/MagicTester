import { cleanup, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import type { UnsupportedCard } from "../../../services/deckCompatibility";
import { SoloCardCheck } from "../SoloCardCheck";

afterEach(cleanup);

const MINSTREL: UnsupportedCard = {
  name: "The Wandering Minstrel",
  gaps: ["Effect:unknown"],
  gap_details: [{ handler: "Effect:unknown", source_text: "Lands you control enter untapped." }],
};

function renderChecked(cards: { unknownCards?: string[]; unsupportedCards?: UnsupportedCard[] }) {
  const onEditDeck = vi.fn();
  render(
    <SoloCardCheck
      check={{ status: "checked", unknownCards: [], unsupportedCards: [], ...cards }}
      deckName="Goblins"
      onEditDeck={onEditDeck}
    />,
  );
  return { onEditDeck };
}

function listedCards() {
  return within(screen.getByRole("list", { name: /may not work correctly/ })).getAllByRole("listitem");
}

describe("SoloCardCheck — cards that may not work", () => {
  it("names the card with the printed line that may be wrong, and no handler tag", () => {
    renderChecked({ unsupportedCards: [MINSTREL] });

    expect(screen.getByText("1 card may not work correctly")).toBeInTheDocument();
    expect(listedCards()).toHaveLength(1);
    expect(listedCards()[0]).toHaveTextContent(/^The Wandering Minstrel\s*Lands you control enter untapped\.$/);
  });

  it("shows each distinct line of a card once, and leaves out a gap that has none", () => {
    renderChecked({
      unsupportedCards: [{
        name: "Planar Nexus",
        gaps: ["Static:type", "Effect:unknown", "Trigger:odd", "Cost:odd"],
        gap_details: [
          { handler: "Static:type", source_text: "This land is every nonbasic land type." },
          { handler: "Effect:unknown", source_text: "This land is every nonbasic land type." },
          { handler: "Trigger:odd", source_text: "{1}, {T}: Add one mana of any color." },
          { handler: "Cost:odd", source_text: "" },
        ],
      }],
    });

    expect(listedCards()[0].textContent).toBe(
      "Planar Nexus" + "This land is every nonbasic land type." + "{1}, {T}: Add one mana of any color.",
    );
  });

  it("falls back to the engine's labels when it sends no line", () => {
    renderChecked({ unsupportedCards: [{ name: "Old Card", gaps: ["Effect:unknown", "Static:type"] }] });

    expect(listedCards()[0]).toHaveTextContent("Effect:unknown, Static:type");
  });

  it("lists every card in the order given", () => {
    const names = Array.from({ length: 25 }, (_, i) => `Card ${i + 1}`);
    renderChecked({ unsupportedCards: names.map((name) => ({ ...MINSTREL, name })) });

    expect(screen.getByText("25 cards may not work correctly")).toBeInTheDocument();
    expect(listedCards().map((item) => within(item).getByText(/^Card/).textContent)).toEqual(names);
  });

  it("says nothing when every card is supported", () => {
    renderChecked({});

    expect(screen.queryByRole("list")).toBeNull();
    expect(screen.queryByText(/card/i)).toBeNull();
  });
});

describe("SoloCardCheck — cards the engine does not know", () => {
  it("names them, says what to do, and opens the deck for editing", async () => {
    const { onEditDeck } = renderChecked({ unknownCards: ["Lightning Blot", "Sol Rign"] });

    const notice = screen.getByRole("alert");
    expect(notice).toHaveTextContent("These cards aren't in the card list. Fix or remove them in your deck to start.");
    expect(within(notice).getAllByRole("listitem").map((item) => item.textContent)).toEqual([
      "Lightning Blot",
      "Sol Rign",
    ]);

    await userEvent.click(within(notice).getByRole("button", { name: "Edit Goblins" }));
    expect(onEditDeck).toHaveBeenCalledOnce();
  });

  it("still lists the cards that may not work", () => {
    renderChecked({ unknownCards: ["Lightning Blot"], unsupportedCards: [MINSTREL] });

    expect(screen.getByRole("alert")).toHaveTextContent("This card isn't in the card list.");
    expect(listedCards()[0]).toHaveTextContent("The Wandering Minstrel");
  });
});

describe("SoloCardCheck — nothing to list", () => {
  const render_ = (status: "failed" | "random" | "checking") =>
    render(<SoloCardCheck check={{ status }} deckName="Goblins" onEditDeck={vi.fn()} />);

  it("says so when the cards could not be checked", () => {
    render_("failed");

    expect(screen.getByRole("alert")).toHaveTextContent("The cards in this deck couldn't be checked.");
  });

  it("says that a random deck cannot be checked first", () => {
    render_("random");

    expect(screen.getByText(/picked when you start, so its cards can't be checked first/)).toBeInTheDocument();
  });

  it("claims nothing while the check runs", () => {
    const { container } = render_("checking");

    expect(container).toBeEmptyDOMElement();
  });
});
