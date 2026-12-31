import { readFileSync } from "node:fs";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { MemoryRouter, Route, Routes } from "react-router";

import { useGameStore } from "../../stores/gameStore.ts";
import { useMultiplayerStore } from "../../stores/multiplayerStore.ts";
import { useUiStore } from "../../stores/uiStore.ts";
import type { ObjectAction } from "../../adapter/types.ts";
import { gameObjectFactory } from "../../test/factories/gameObjectFactory.ts";
import { DIALOG_PROMPTS, dialogPromptState, type DialogPrompt } from "../../test/fixtures/dialogPrompts.ts";
import { setWindowSize } from "../../test/helpers/windowSize.ts";
import { GamePage } from "../GamePage.tsx";

vi.mock("../../providers/GameProvider.tsx", () => ({
  GameProvider: ({ children }: { children: React.ReactNode }) => <>{children}</>,
}));
vi.mock("../../game/sessionCleanup.ts", () => ({ clearPromptOverlayState: vi.fn() }));
vi.mock("../../hooks/useGameDispatch.ts", () => ({ useGameDispatch: () => vi.fn() }));
vi.mock("../../game/dispatch.ts", async (original) => ({
  ...await original<typeof import("../../game/dispatch.ts")>(),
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

const css = readFileSync(`${process.cwd()}/src/index.css`, "utf8");
/** The spellings of a small text size that the box raises to 13px. */
const RAISED_SIZES = [...(/\[data-dialog-surface="box"\]\s+:is\((\[class\*="text-\[[^{]*)\{/.exec(css)?.[1] ?? "").matchAll(/"(text-\[[^"]+\])"/g)]
  .map(([, spelling]) => spelling);
/** The fills that the box darkens under white text: `emerald-500` and the like. */
const DARKENED_FILLS = [...(/\[data-dialog-surface="box"\] \.text-white \{([^}]*)\}/.exec(css)?.[1] ?? "").matchAll(/--color-([a-z]+-\d+):/g)]
  .map(([, fill]) => fill);

/** The tones on which white text has less contrast than 4.5 to 1. */
const LIGHT_FILL = /-[1-4]00$|-500$|^(amber|cyan|emerald|green|lime|orange|sky|teal|yellow)-600$/;

const PIXELS = { px: 1, rem: 16, em: 16 } as const;

/** Text sizes under 13px that `index.css` does not know, and light fills under white text that it leaves light. */
function unreadable(root: Element): string[] {
  return [...root.querySelectorAll("[class]")].flatMap((element) => {
    const classes = element.getAttribute("class")!.split(/\s+/);
    const small = classes.filter((name) => {
      const [, spelling, size, unit] = /(text-\[([\d.]+)(px|rem|em)\])$/.exec(name) ?? [];
      return spelling && Number(size) * PIXELS[unit as keyof typeof PIXELS] < 13 && !RAISED_SIZES.includes(spelling);
    });
    const light = !classes.includes("text-white") ? [] : classes.filter((name) => {
      const [, fill, opacity = "100"] = /^bg-([a-z]+-\d+)(?:\/(\d+))?$/.exec(name) ?? [];
      return fill && LIGHT_FILL.test(fill) && Number(opacity) >= 60 && !DARKENED_FILLS.includes(fill);
    });
    return [...small, ...light];
  });
}

it("reads the box's rules from the style sheet", () => {
  expect(RAISED_SIZES).toEqual(["text-[10px]", "text-[11px]", "text-[0.55em]", "text-[0.62rem]", "text-[0.68rem]"]);
  expect(DARKENED_FILLS).toContain("emerald-600");
});

/** The abilities of a planeswalker, each with its cost on a shield. */
function planeswalkersAbilities(): DialogPrompt {
  const id = 70;
  const actions = [0, 1].map((ability_index) => ({ type: "ActivateAbility", data: { source_id: id, ability_index } })) as ObjectAction[];
  const { waitingFor } = DIALOG_PROMPTS.find(({ name }) => name === "AbilityChoiceModal")!;
  const planeswalker = gameObjectFactory.withId(id).named("Vivien Reid").build({
    zone: "Battlefield",
    abilities: [
      { description: "Look at the top four cards of your library.", cost: { type: "Loyalty", amount: 1 } },
      { description: "Destroy target artifact.", cost: { type: "Loyalty", amount: -3 } },
    ] as never,
  });
  return {
    name: "AbilityChoiceModal of a planeswalker", waitingFor,
    state: { objects: { ...dialogPromptState({ waitingFor }).objects, [id]: planeswalker }, battlefield: [id] },
    ui: { pendingAbilityChoice: { objectId: id, actions } },
    legalActionsByObject: { [id]: actions },
    main: /Destroy target artifact/,
  };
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

  it.each([...DIALOG_PROMPTS, planeswalkersAbilities()].map((prompt) => [prompt.name, prompt] as const))("%s", (_name, prompt) => {
    act(() => {
      useGameStore.setState({
        gameMode: "ai",
        soloPractice: true,
        gameState: dialogPromptState(prompt),
        waitingFor: prompt.waitingFor,
        legalActions: prompt.legalActions ?? [],
        legalActionsByObject: prompt.legalActionsByObject ?? {},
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
    // One prompt and no more: the engine's prompts have a place of their own, and what a click opened stands after it.
    const [asked, ...opened] = box!.children;
    expect([...asked.children, ...opened]).toHaveLength(1);
    expect(decisionBox.querySelector("[data-table-decision]"), "and nothing else asks").toBeNull();
    const [main] = within(box!).getAllByRole("button", { name: prompt.main });
    expect(main).toBeDefined();
    // The shortcuts of the page (Enter ends the turn, Space passes) leave the keys to a focused answer.
    for (const key of ["Enter", " "]) {
      expect(fireEvent.keyDown(main, { key }), `"${key}" on ${main.textContent} stays its own`).toBe(true);
    }
    expect(escapes(box!).join("\n")).toBe("");
    // A card it shows can be read in the preview. (A scheme stands beside its own text.)
    if (prompt.name !== "SchemesDialog") {
      for (const card of box!.querySelectorAll("img[src='card.png']")) {
        expect(card.closest("[data-card-hover]"), `${card.getAttribute("alt")} in the preview`).not.toBeNull();
      }
    }
    expect(unreadable(box!)).toEqual([]);
    const card = box!.querySelector<HTMLElement>("button[data-card-hover]:not(:disabled), [data-card-hover] button:not(:disabled)");
    if (card) {
      fireEvent.click(card);
      expect(unreadable(box!), "with a card chosen").toEqual([]);
    }
    // Nor does it open a window anywhere else.
    expect([...document.querySelectorAll("[role='dialog']")].filter((dialog) => !box!.contains(dialog))).toEqual([]);
  });
});
