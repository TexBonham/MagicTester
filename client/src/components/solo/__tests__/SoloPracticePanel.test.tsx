import { cleanup, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { SoloPracticePanel } from "../SoloPracticePanel";

afterEach(cleanup);

const PLANAR_NEXUS = {
  name: "Planar Nexus",
  gaps: ["Static:type"],
  gap_details: [{ handler: "Static:type", source_text: "This land is every nonbasic land type." }],
};

function renderPanel(props: Partial<Parameters<typeof SoloPracticePanel>[0]> = {}) {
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
      {...props}
    />,
  );
  // The opponent counts are radios, and the deck editor's button comes before it.
  const start = screen.getAllByRole("button").at(-1)!;
  return { onStart, start };
}

describe("SoloPracticePanel", () => {
  it("shows the chosen deck and what the opponents do", () => {
    renderPanel();

    expect(screen.getByText("Goblins")).toBeInTheDocument();
    expect(screen.getByText(
      "They play a land each turn, do nothing else except the events below, and start at 40 life.",
    )).toBeInTheDocument();
  });

  it("starts against one opponent unless another count is picked", async () => {
    const { onStart, start } = renderPanel();

    expect(screen.getAllByRole("radio").map((radio) => radio.textContent)).toEqual(["1", "2", "3"]);
    expect(screen.getByRole("radio", { name: "1" })).toBeChecked();
    await userEvent.click(start);

    expect(onStart).toHaveBeenCalledExactlyOnceWith(1, []);
  });

  it("starts against the picked number of opponents", async () => {
    const { onStart, start } = renderPanel();

    await userEvent.click(screen.getByRole("radio", { name: "3" }));
    expect(screen.getByRole("radio", { name: "3" })).toBeChecked();
    expect(screen.getByRole("radio", { name: "1" })).not.toBeChecked();
    await userEvent.click(start);

    expect(onStart).toHaveBeenCalledExactlyOnceWith(3, []);
  });

  it("cannot start without a deck", async () => {
    const { onStart, start } = renderPanel({ deckName: null, cardCheck: null });

    expect(screen.getByText("Select a deck")).toBeInTheDocument();
    expect(start).toBeDisabled();
    await userEvent.click(start);
    expect(onStart).not.toHaveBeenCalled();
  });

  it("cannot start with a deck that has a problem, and says what it is", () => {
    const { start } = renderPanel({ deckProblem: "Black Lotus is banned." });

    expect(screen.getByText("Black Lotus is banned.")).toBeInTheDocument();
    expect(start).toBeDisabled();
  });

  it("cannot start while card data loads", () => {
    const { start } = renderPanel({ loading: true });

    expect(start).toBeDisabled();
  });

  it("shows why the last start failed", () => {
    const { start } = renderPanel({ setupError: "Deck has 99 cards" });

    expect(screen.getByRole("alert")).toHaveTextContent("Deck has 99 cards");
    expect(start).toBeEnabled();
  });
});

describe("SoloPracticePanel — card check", () => {
  it("offers a plain start when every card is supported", () => {
    const { start } = renderPanel();

    expect(start).toBeEnabled();
    expect(start).toHaveTextContent("Start Practice");
  });

  it("lists unsupported cards and lets the player start anyway", async () => {
    const { onStart, start } = renderPanel({
      cardCheck: { status: "checked", unknownCards: [], unsupportedCards: [PLANAR_NEXUS] },
    });

    expect(screen.getByText("Planar Nexus")).toBeInTheDocument();
    expect(screen.getByText("This land is every nonbasic land type.")).toBeInTheDocument();
    expect(start).toHaveTextContent("Play anyway");
    await userEvent.click(start);
    expect(onStart).toHaveBeenCalledExactlyOnceWith(1, []);
  });

  it("names an unknown card and offers no way to start", async () => {
    const { onStart, start } = renderPanel({
      cardCheck: { status: "checked", unknownCards: ["Sol Rign"], unsupportedCards: [PLANAR_NEXUS] },
    });

    expect(screen.getByText("Sol Rign")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Play anyway" })).toBeNull();
    expect(start).toBeDisabled();
    await userEvent.click(start);
    expect(onStart).not.toHaveBeenCalled();
  });

  it("names unknown cards once when the engine's legality reason names them too", () => {
    renderPanel({
      deckProblem: "Unknown cards: Sol Rign",
      cardCheck: { status: "checked", unknownCards: ["Sol Rign"], unsupportedCards: [] },
    });

    expect(screen.getAllByText(/Sol Rign/)).toHaveLength(1);
  });

  it("waits for the check, and says so", async () => {
    const { onStart, start } = renderPanel({ cardCheck: { status: "checking" } });

    expect(start).toHaveTextContent("Checking cards…");
    expect(start).toBeDisabled();
    await userEvent.click(start);
    expect(onStart).not.toHaveBeenCalled();
  });

  it("does not lock the player out when the check fails, nor pass for a clean deck", async () => {
    const { onStart, start } = renderPanel({ cardCheck: { status: "failed" } });

    expect(screen.getByRole("alert")).toHaveTextContent("couldn't be checked");
    expect(start).toHaveTextContent("Play anyway");
    await userEvent.click(start);
    expect(onStart).toHaveBeenCalledOnce();
  });

  it("cannot start with a deck that cannot be read, and says so", async () => {
    const { onStart, start } = renderPanel({ cardCheck: { status: "unreadable" } });

    expect(screen.getByRole("alert")).toHaveTextContent("Could not load deck. Try re-importing it.");
    expect(start).toBeDisabled();
    expect(start).toHaveTextContent("Start Practice");
    await userEvent.click(start);
    expect(onStart).not.toHaveBeenCalled();
  });

  it("starts with a random deck, which cannot be checked first", () => {
    const { start } = renderPanel({ deckName: "Random Deck", cardCheck: { status: "random" } });

    expect(screen.getByText(/can't be checked first/)).toBeInTheDocument();
    expect(start).toHaveTextContent("Start Practice");
    expect(start).toBeEnabled();
  });

  it("does not offer to play a deck that is not legal anyway", () => {
    const { start } = renderPanel({
      deckProblem: "Black Lotus is banned.",
      cardCheck: { status: "checked", unknownCards: [], unsupportedCards: [PLANAR_NEXUS] },
    });

    expect(start).toBeDisabled();
    expect(start).toHaveTextContent("Start Practice");
  });
});
