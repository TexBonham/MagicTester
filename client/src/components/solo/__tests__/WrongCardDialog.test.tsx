import "fake-indexeddb/auto";
import { act, cleanup, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MotionGlobalConfig } from "framer-motion";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import {
  countCardReports,
  deleteCardReports,
  exportCardReports,
  saveCardReport,
  type CardReport,
} from "../../../services/cardReports";
import { useGameStore } from "../../../stores/gameStore";
import { useMultiplayerStore } from "../../../stores/multiplayerStore";
import { useUiStore } from "../../../stores/uiStore";
import { buildEngineAdapterMock } from "../../../test/factories/engineAdapterFactory";
import { gameObjectFactory } from "../../../test/factories/gameObjectFactory";
import { gameStateFactory } from "../../../test/factories/gameStateFactory";
import { setGameStoreForTest } from "../../../test/helpers/gameStoreHelpers";
import { WrongCardDialog } from "../WrongCardDialog";

const card = (id: number, name: string, zone: "Battlefield" | "Hand" | "Library" | "Graveyard" | "Command", visible = true) =>
  gameObjectFactory.withId(id).named(name).build({ zone, display_visible_to_viewer: visible });

const BOARD = gameStateFactory
  .withPlayers(0, 1)
  .withObjects(
    card(1, "Forest", "Battlefield"),
    card(2, "Forest", "Hand"),
    card(3, "Sol Ring", "Battlefield"),
    card(4, "Brainstorm", "Graveyard"),
    card(5, "Atraxa, Praetors' Voice", "Command"),
    card(6, "Island", "Library"),
    card(7, "Hidden Card", "Hand", false),
  )
  .onTurn(7)
  .priority(0)
  .build();

const ENGINE_SAVE = '{"state":{"turn_number":7},"precast_shortcut_runtime":null}';

function openDialog(exportPersistenceState = vi.fn(async () => ENGINE_SAVE), objectId?: number) {
  setGameStoreForTest({ soloPractice: true, gameState: BOARD, adapter: buildEngineAdapterMock(BOARD, { exportPersistenceState }) });
  const view = render(<WrongCardDialog />);
  act(() => useUiStore.getState().openWrongCardDialog(objectId));
  return view;
}

const cardChoices = () => screen.getAllByRole("radio").map((radio) => radio.closest("label")!.textContent);
const note = () => screen.getByRole("textbox", { name: "What went wrong? (optional)" });
const save = () => screen.getByRole("button", { name: "Save report" });
const toasts = () => [...useMultiplayerStore.getState().toasts.values()].map(({ message }) => message);
const savedReports = async () => JSON.parse(await (await exportCardReports()).text()) as CardReport[];

function stored(cardName: string): CardReport {
  return { card: cardName, turn: 2, note: "", savedAt: "2026-12-20T08:00:00.000Z", build: "0a1b2c3", state: ENGINE_SAVE };
}

/** What the browser does with a write it has no room for. */
function fillStorage() {
  return vi.spyOn(IDBObjectStore.prototype, "put").mockImplementation(() => {
    throw new DOMException("", "QuotaExceededError");
  });
}

beforeEach(async () => {
  MotionGlobalConfig.skipAnimations = true;
  await deleteCardReports();
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  MotionGlobalConfig.skipAnimations = false;
  act(() => {
    useUiStore.setState({ wrongCardDialogOpen: false, selectedObjectId: null, inspectedObjectId: null });
    useMultiplayerStore.getState().clearAllToasts();
    useGameStore.getState().reset();
  });
});

describe("WrongCardDialog", () => {
  it("offers each card the player can see once, and narrows the list as they type", async () => {
    openDialog();

    expect(cardChoices()).toEqual(["Atraxa, Praetors' Voice", "Brainstorm", "Forest", "Sol Ring"]);

    await userEvent.type(screen.getByRole("textbox", { name: "Type to filter" }), "sol");
    expect(cardChoices()).toEqual(["Sol Ring"]);

    await userEvent.type(screen.getByRole("textbox", { name: "Type to filter" }), "x");
    expect(screen.queryByRole("radio")).toBeNull();
    expect(screen.getByText("No card in sight has that name.")).toBeInTheDocument();
  });

  it("keeps the chosen card in the list, whatever is typed", async () => {
    openDialog();

    await userEvent.click(screen.getByRole("radio", { name: "Forest" }));
    await userEvent.type(screen.getByRole("textbox", { name: "Type to filter" }), "brain");

    expect(cardChoices()).toEqual(["Brainstorm", "Forest"]);
    expect(screen.getByRole("radio", { name: "Forest" })).toBeChecked();
  });

  it("starts with no card chosen, and then nothing can be saved", () => {
    openDialog();

    for (const radio of screen.getAllByRole("radio")) expect(radio).not.toBeChecked();
    expect(save()).toBeDisabled();
  });

  it("starts from the card the player had selected", () => {
    act(() => useUiStore.setState({ selectedObjectId: 3 }));
    openDialog();

    expect(screen.getByRole("radio", { name: "Sol Ring" })).toBeChecked();
  });

  it("starts from the card it was opened for, whatever else is selected", () => {
    act(() => useUiStore.setState({ selectedObjectId: 3 }));
    openDialog(undefined, 4);

    expect(screen.getByRole("radio", { name: "Brainstorm" })).toBeChecked();
  });

  it("offers the card it was opened for also when that is in a library, as during a search", () => {
    openDialog(undefined, 6);

    expect(screen.getByRole("radio", { name: "Island" })).toBeChecked();
    expect(cardChoices()).toEqual(["Atraxa, Praetors' Voice", "Brainstorm", "Forest", "Island", "Sol Ring"]);
  });

  it("forgets that card when it is closed", async () => {
    openDialog(undefined, 4);
    act(() => useUiStore.getState().closeWrongCardDialog());
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    act(() => useUiStore.getState().openWrongCardDialog());

    for (const radio of screen.getAllByRole("radio")) expect(radio).not.toBeChecked();
  });

  it("saves the card, the note and the game as it stood when the dialog opened", async () => {
    let live = ENGINE_SAVE;
    openDialog(vi.fn(async () => live));
    live = '{"state":{"turn_number":8}}';
    act(() => useGameStore.setState({ gameState: { ...BOARD, turn_number: 8 } }));

    await userEvent.click(screen.getByRole("radio", { name: "Brainstorm" }));
    await userEvent.type(note(), " It drew four cards. ");
    const before = Date.now();
    await userEvent.click(save());

    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    const [report, ...others] = await savedReports();
    expect(others).toEqual([]);
    expect(report).toEqual({
      card: "Brainstorm",
      turn: 7,
      note: "It drew four cards.",
      savedAt: expect.any(String),
      build: __BUILD_HASH__,
      state: ENGINE_SAVE,
    });
    expect(__BUILD_HASH__).toMatch(/./);
    expect(Date.parse(report.savedAt)).toBeGreaterThanOrEqual(before);
    expect(toasts()).toEqual(["Report saved: Brainstorm"]);
  });

  it("needs no note", async () => {
    openDialog();

    await userEvent.click(screen.getByRole("radio", { name: "Forest" }));
    await userEvent.click(save());

    await waitFor(async () => expect(await savedReports()).toMatchObject([{ card: "Forest", note: "" }]));
  });

  it("says so when the storage is full, keeps what was typed, and offers the way out", async () => {
    await saveCardReport(stored("Sol Ring"));
    openDialog();
    await userEvent.click(screen.getByRole("radio", { name: "Brainstorm" }));
    await userEvent.type(note(), "It drew four cards.");
    const full = fillStorage();

    await userEvent.click(save());

    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("The browser has no storage space left, so the report wasn't saved.");
    expect(alert).toHaveTextContent("download all reports, delete them, then save again");
    expect(note()).toHaveValue("It drew four cards.");
    expect(screen.getByRole("radio", { name: "Brainstorm" })).toBeChecked();

    // Deleting makes room, and the report on screen can then be saved.
    full.mockRestore();
    await userEvent.click(screen.getByRole("button", { name: "Delete all" }));
    await userEvent.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Delete all" }));
    await waitFor(() => expect(screen.queryByRole("alert")).toBeNull());
    await userEvent.click(save());

    await waitFor(async () => expect(await savedReports()).toMatchObject([{ card: "Brainstorm", note: "It drew four cards." }]));
  });

  it("does not suggest deleting reports when none are taking the room", async () => {
    openDialog();
    await userEvent.click(screen.getByRole("radio", { name: "Brainstorm" }));
    fillStorage();

    await userEvent.click(save());

    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("no storage space left");
    expect(alert).not.toHaveTextContent("delete them");
  });

  it("can be saved again after the engine failed to hand over the game", async () => {
    openDialog(vi.fn(async () => ENGINE_SAVE).mockRejectedValueOnce(new Error("engine busy")));
    await userEvent.click(screen.getByRole("radio", { name: "Forest" }));

    await userEvent.click(save());
    expect(await screen.findByRole("alert")).toHaveTextContent("The report wasn't saved. Try again.");
    await userEvent.click(save());

    await waitFor(async () => expect(await savedReports()).toMatchObject([{ card: "Forest", state: ENGINE_SAVE }]));
  });

  it("tells of a failed save even when the dialog was closed meanwhile", async () => {
    let fail!: (error: Error) => void;
    openDialog(vi.fn(() => new Promise<string>((_, reject) => { fail = reject; })));
    await userEvent.click(screen.getByRole("radio", { name: "Forest" }));
    await userEvent.click(save());
    await userEvent.click(screen.getAllByRole("button", { name: "Close This card is wrong" })[0]);

    act(() => fail(new Error("engine gone")));

    await waitFor(() => expect(toasts()).toEqual(["The report wasn't saved. Try again."]));
  });

  it("leaves a dialog opened again alone when an earlier save finishes", async () => {
    let finish!: (json: string) => void;
    openDialog(vi.fn(async () => ENGINE_SAVE).mockImplementationOnce(() => new Promise<string>((resolve) => { finish = resolve; })));
    await userEvent.click(screen.getByRole("radio", { name: "Forest" }));
    await userEvent.click(save());
    await userEvent.click(screen.getAllByRole("button", { name: "Close This card is wrong" })[0]);
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    act(() => useUiStore.getState().openWrongCardDialog());

    act(() => finish(ENGINE_SAVE));

    await waitFor(() => expect(toasts()).toEqual(["Report saved: Forest"]));
    expect(screen.getByRole("dialog")).toBeInTheDocument();
  });

  it("does not come back in the next game when the page was left with it open", () => {
    const { unmount } = openDialog();
    unmount();

    render(<WrongCardDialog />);

    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("shows only in solo practice", async () => {
    openDialog();

    act(() => useGameStore.setState({ soloPractice: false }));

    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  });

  it("downloads every report as one file", async () => {
    await saveCardReport(stored("Sol Ring"));
    await saveCardReport(stored("Brainstorm"));
    const files: Blob[] = [];
    vi.stubGlobal("showSaveFilePicker", undefined);
    vi.spyOn(URL, "createObjectURL").mockImplementation((file) => {
      files.push(file as Blob);
      return "blob:reports";
    });
    const click = vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(() => {});
    openDialog();

    await userEvent.click(await screen.findByRole("button", { name: "Download all reports (2)" }));

    await waitFor(() => expect(click).toHaveBeenCalledOnce());
    expect((click.mock.contexts[0] as HTMLAnchorElement).download).toMatch(/^card-reports-.+\.json$/);
    expect(files).toHaveLength(1);
    expect((JSON.parse(await files[0].text()) as CardReport[]).map((report) => report.card).sort())
      .toEqual(["Brainstorm", "Sol Ring"]);
  });

  it("deletes the reports only after a confirmation", async () => {
    await saveCardReport(stored("Sol Ring"));
    openDialog();

    await userEvent.click(await screen.findByRole("button", { name: "Delete all" }));
    await userEvent.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Cancel" }));
    expect(await countCardReports()).toBe(1);

    await userEvent.click(screen.getByRole("button", { name: "Delete all" }));
    await userEvent.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Delete all" }));

    await waitFor(async () => expect(await countCardReports()).toBe(0));
    await waitFor(() => expect(screen.queryByRole("button", { name: /Download all reports/ })).toBeNull());
  });
});
