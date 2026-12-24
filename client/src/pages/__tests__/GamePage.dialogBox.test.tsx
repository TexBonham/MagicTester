import { act, cleanup, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { MemoryRouter, Route, Routes } from "react-router";

import { useGameStore } from "../../stores/gameStore.ts";
import { useMultiplayerStore } from "../../stores/multiplayerStore.ts";
import { useUiStore } from "../../stores/uiStore.ts";
import { DIALOG_PROMPTS, dialogPromptState } from "../../test/fixtures/dialogPrompts.ts";
import { setWindowSize } from "../../test/helpers/windowSize.ts";
import { GamePage } from "../GamePage.tsx";

vi.mock("../../providers/GameProvider.tsx", () => ({
  GameProvider: ({ children }: { children: React.ReactNode }) => <>{children}</>,
}));
vi.mock("../../game/sessionCleanup.ts", () => ({ clearPromptOverlayState: vi.fn() }));
vi.mock("../../hooks/useGameDispatch.ts", () => ({ useGameDispatch: () => vi.fn() }));
vi.mock("../../game/dispatch.ts", () => ({
  dispatchAction: vi.fn(),
  dispatchResolveAll: vi.fn(),
  undoLastAction: vi.fn(),
  processRemoteUpdate: vi.fn(),
  restoreGameState: vi.fn(),
  currentSnapshot: new Map(),
}));
vi.mock("../../hooks/useCardImage.ts", () => ({
  useCardImage: () => ({ src: "card.png", isLoading: false, isRotated: false, isFlip: false }),
  useCardBackImage: () => ({ src: null, isLoading: false }),
}));
vi.mock("../../audio/useAudioContext.ts", () => ({ useAudioContext: () => undefined }));
vi.mock("../../hooks/useGameplayPreferencesSync.ts", () => ({ useGameplayPreferencesSync: () => undefined }));
vi.mock("../../hooks/useCardDataMeta.ts", () => ({ useCardDataMeta: () => null, formatRelativeDate: () => "" }));
vi.mock("../../components/board/BattlefieldBackground.tsx", () => ({ BattlefieldBackground: () => null }));
vi.mock("../../components/stack/StackDisplay.tsx", () => ({ StackDisplay: () => null }));
vi.mock("../../components/board/GameBoard.tsx", () => ({ GameBoard: () => null }));
vi.mock("../../components/chrome/GameMenu.tsx", () => ({ GameMenu: () => null }));

/** What makes an element leave the box: a place on the screen, or a size taken from it. */
const SCREEN_CLASS = /(^|[\s:])fixed(\s|$)|\d(d|s|l)?v[hw]\b/;

function escapes(root: Element): string[] {
  return [root, ...root.querySelectorAll("*")]
    .filter((element) => SCREEN_CLASS.test(element.getAttribute("class") ?? "")
      || /position:\s*fixed|\d(d|s|l)?v[hw]\b/.test(element.getAttribute("style") ?? ""))
    .map((element) => `<${element.tagName.toLowerCase()} class="${element.getAttribute("class")}" style="${element.getAttribute("style") ?? ""}">`);
}

describe("every prompt of the game page, in the table view", () => {
  let restoreWindow: () => void;
  beforeEach(() => {
    restoreWindow = setWindowSize(1536, 864);
    act(() => {
      useMultiplayerStore.setState({ playerNames: new Map(), isSpectator: false, actionPending: false });
      useUiStore.setState({ pendingAbilityChoice: null, enchantmentsDialogPlayer: null, schemesDialogOpen: false, selectedCardIds: [] });
    });
  });
  afterEach(() => {
    cleanup();
    act(() => {
      restoreWindow();
      useGameStore.getState().reset();
      useGameStore.setState({ soloPractice: false });
    });
  });

  it.each(DIALOG_PROMPTS.map((prompt) => [prompt.name, prompt] as const))("%s", (_name, prompt) => {
    act(() => {
      useGameStore.setState({
        gameMode: "ai",
        soloPractice: true,
        gameState: dialogPromptState(prompt),
        waitingFor: prompt.waitingFor,
        legalActions: prompt.legalActions ?? [],
        legalActionsByObject: prompt.legalActionsByObject ?? {},
        dispatch: vi.fn(),
      });
      if (prompt.ui) useUiStore.setState(prompt.ui);
    });
    render(
      <MemoryRouter initialEntries={["/game/box?mode=ai"]}>
        <Routes><Route path="/game/:id" element={<GamePage />} /></Routes>
      </MemoryRouter>,
    );

    const decisionBox = screen.getByRole("region", { name: "Your decision" });
    const box = decisionBox.querySelector<HTMLElement>("[data-dialog-surface='box']");
    expect(box, "the decision box holds the prompt").not.toBeNull();
    // Only the last of several is shown.
    expect(box!.childElementCount).toBe(1);
    expect(decisionBox.querySelector("[data-table-decision]"), "and nothing else asks").toBeNull();
    expect(within(box!).getAllByRole("button", { name: prompt.main }).length).toBeGreaterThan(0);
    expect(escapes(box!).join("\n")).toBe("");
    // A card it shows can be read in the preview. (A scheme stands beside its own text.)
    if (prompt.name !== "SchemesDialog") {
      for (const card of box!.querySelectorAll("img[src='card.png']")) {
        expect(card.closest("[data-card-hover]"), `${card.getAttribute("alt")} in the preview`).not.toBeNull();
      }
    }
    // Nor does it open a window anywhere else.
    expect([...document.querySelectorAll("[role='dialog']")].filter((dialog) => !box!.contains(dialog))).toEqual([]);
  });
});
