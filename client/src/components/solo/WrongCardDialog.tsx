import { useCallback, useEffect, useRef, useState, type RefObject } from "react";
import { useTranslation } from "react-i18next";

import type { GameObject, GameState } from "../../adapter/types";
import {
  countCardReports,
  deleteCardReports,
  exportCardReports,
  isStorageFull,
  saveCardReport,
} from "../../services/cardReports";
import { downloadBlob } from "../../services/fileDownload";
import { getPlayerId } from "../../hooks/usePlayerId";
import { useGameStore } from "../../stores/gameStore";
import { useMultiplayerStore } from "../../stores/multiplayerStore";
import { useUiStore } from "../../stores/uiStore";
import { isObjectReportableToViewer } from "../../viewmodel/gameStateView";
import { reportIdentity } from "../../viewmodel/reportIdentity";
import { menuButtonClass } from "../menu/buttonStyles";
import { ConfirmDialog } from "../ui/ConfirmDialog";
import { ModalPanelShell } from "../ui/ModalPanelShell";
import { SoloNotice } from "./SoloCardCheck";

/**
 * Solo practice's "This card is wrong": keeps the card, a note and the whole game on this computer, for
 * the list of cards to fix. The reports belong to no game, so all of them are downloaded and deleted here.
 */
export function WrongCardDialog({
  returnFocusRef,
}: {
  returnFocusRef?: RefObject<HTMLElement | SVGElement | null>;
}) {
  const { t } = useTranslation("game");
  const soloPractice = useGameStore((s) => s.soloPractice);
  const open = useUiStore((s) => s.wrongCardDialogOpen) && soloPractice;
  const close = useUiStore((s) => s.closeWrongCardDialog);
  // Left open, it must not come back in the next game.
  useEffect(() => close, [close]);

  return (
    <ModalPanelShell
      open={open}
      eyebrow={t("solo.title")}
      title={t("solo.wrongCard.title")}
      subtitle={t("solo.wrongCard.subtitle")}
      onClose={close}
      returnFocusRef={returnFocusRef}
      maxWidthClassName="max-w-lg"
      bodyClassName="overflow-y-auto"
    >
      <WrongCardForm onSaved={close} />
    </ModalPanelShell>
  );
}

/** Whether the player sees this card in the game. A library is not a place they look at. */
function isInSight(gameState: GameState, object: GameObject): boolean {
  return object.zone !== "Library" && isObjectReportableToViewer(gameState, object, getPlayerId());
}

/** The names to choose from: every card in sight, and the one at hand. */
function cardChoices(gameState: GameState, atHand: string | null): string[] {
  const names = new Set(
    Object.values(gameState.objects)
      .filter((object) => isInSight(gameState, object))
      .map((object) => reportIdentity(object).name),
  );
  if (atHand !== null) names.add(atHand);
  return [...names].sort((a, b) => a.localeCompare(b));
}

/** The card the dialog was opened for, or else the one the player had selected or was looking at. */
function cardAtHand(gameState: GameState): string | null {
  const { wrongCardObjectId, selectedObjectId, inspectedObjectId } = useUiStore.getState();
  const id = wrongCardObjectId ?? selectedObjectId ?? inspectedObjectId;
  const object = id === null ? undefined : gameState.objects[id];
  // The dialog opens for a card from beside its picture, so the player sees that card wherever it is.
  return object && (id === wrongCardObjectId || isInSight(gameState, object)) ? reportIdentity(object).name : null;
}

/** The game as it stands now. It plays on behind the dialog, so this is read when the dialog opens. */
function captureMoment(): { turn: number; state: Promise<string> } {
  const { adapter, gameState } = useGameStore.getState();
  const state = adapter?.exportPersistenceState?.() ?? Promise.reject(new Error("No engine holds this game"));
  // A failure is told when the player saves.
  state.catch(() => {});
  return { turn: gameState?.turn_number ?? 0, state };
}

type Problem = "storageFull" | "saveFailed" | "downloadFailed" | "deleteFailed";

function WrongCardForm({ onSaved }: { onSaved: () => void }) {
  const { t } = useTranslation("game");
  const [moment, setMoment] = useState(captureMoment);
  const [{ cards, atHand }] = useState(() => {
    const { gameState } = useGameStore.getState();
    if (!gameState) return { cards: [], atHand: null };
    const atHand = cardAtHand(gameState);
    return { cards: cardChoices(gameState, atHand), atHand };
  });
  const [card, setCard] = useState(atHand);
  const [filter, setFilter] = useState("");
  const [note, setNote] = useState("");
  const [saving, setSaving] = useState(false);
  const [problem, setProblem] = useState<Problem | null>(null);
  const [reportCount, setReportCount] = useState(0);
  const [confirmingDelete, setConfirmingDelete] = useState(false);

  const countReports = useCallback(() => countCardReports().then(setReportCount, () => {}), []);
  useEffect(() => void countReports(), [countReports]);

  // The player may close the dialog, or close it and open it again, while a report is being saved.
  const mounted = useRef(false);
  useEffect(() => {
    mounted.current = true;
    return () => { mounted.current = false; };
  }, []);
  const stillOpen = () => mounted.current && useUiStore.getState().wrongCardDialogOpen;

  const query = filter.trim().toLowerCase();
  // The chosen card stays in the list, so the player always sees what they are about to report.
  const shown = cards.filter((name) => name === card || name.toLowerCase().includes(query));

  const save = async () => {
    if (card === null) return;
    setSaving(true);
    setProblem(null);
    try {
      const state = await moment.state.catch((error: unknown) => {
        setMoment(captureMoment());
        throw error;
      });
      const savedAt = new Date().toISOString();
      await saveCardReport({ card, turn: moment.turn, note: note.trim(), savedAt, build: __BUILD_HASH__, state });
      useMultiplayerStore.getState().showToast(t("solo.wrongCard.saved", { card }));
      if (stillOpen()) onSaved();
    } catch (error) {
      if (!stillOpen()) {
        useMultiplayerStore.getState().showToast(t("solo.wrongCard.saveFailed"));
        return;
      }
      setProblem(isStorageFull(error) ? "storageFull" : "saveFailed");
      setSaving(false);
    }
  };

  const downloadAll = async () => {
    const filename = `card-reports-${new Date().toISOString().replace(/[:.]/g, "-")}.json`;
    try {
      const result = await downloadBlob(filename, await exportCardReports(), [
        { description: "JSON", accept: { "application/json": [".json"] } },
      ]);
      if (result.kind === "failed") setProblem("downloadFailed");
    } catch (error) {
      // The player closed the browser's "save as" window.
      if (error instanceof DOMException && error.name === "AbortError") return;
      setProblem("downloadFailed");
    }
  };

  const deleteAll = async () => {
    setConfirmingDelete(false);
    try {
      await deleteCardReports();
      setProblem(null);
    } catch {
      setProblem("deleteFailed");
    }
    await countReports();
  };

  return (
    <div className="flex flex-col gap-4 px-4 py-4 lg:px-6">
      <div className="flex flex-col gap-2">
        <span className="text-xs text-slate-400">{t("solo.wrongCard.card")}</span>
        <input
          type="text"
          value={filter}
          onChange={(event) => setFilter(event.target.value)}
          placeholder={t("solo.wrongCard.filter")}
          aria-label={t("solo.wrongCard.filter")}
          className={FIELD_CLASS}
        />
        <div
          role="radiogroup"
          aria-label={t("solo.wrongCard.card")}
          className="thin-scrollbar h-48 overflow-y-auto rounded-[8px] border border-white/10 bg-black/18 p-1"
        >
          {shown.length === 0 && (
            <p className="px-3 py-2 text-sm text-slate-400">{t("solo.wrongCard.noMatch")}</p>
          )}
          {shown.map((name) => (
            <label
              key={name}
              className="flex cursor-pointer items-center gap-3 rounded-[6px] px-3 py-2 text-sm text-slate-200 hover:bg-white/6 has-[:checked]:bg-indigo-500/25 has-[:checked]:text-white has-[:focus-visible]:ring-2 has-[:focus-visible]:ring-white/35"
            >
              <input
                type="radio"
                name="wrong-card"
                checked={name === card}
                onChange={() => setCard(name)}
                className="shrink-0 accent-indigo-400 outline-none"
              />
              {name}
            </label>
          ))}
        </div>
      </div>

      <label className="flex flex-col gap-2 text-xs text-slate-400">
        {t("solo.wrongCard.note")}
        <textarea
          rows={3}
          value={note}
          onChange={(event) => setNote(event.target.value)}
          className={`${FIELD_CLASS} resize-y`}
        />
      </label>

      {problem && (
        <SoloNotice>
          {t(`solo.wrongCard.${problem}`)}
          {problem === "storageFull" && reportCount > 0 && ` ${t("solo.wrongCard.makeRoom")}`}
        </SoloNotice>
      )}

      <button
        type="button"
        onClick={() => void save()}
        disabled={card === null || saving}
        className={menuButtonClass({ tone: "emerald", size: "sm", disabled: card === null || saving })}
      >
        {saving ? t("solo.wrongCard.saving") : t("solo.wrongCard.save")}
      </button>

      {reportCount > 0 && (
        <div className="flex flex-wrap justify-between gap-2 border-t border-white/10 pt-4">
          <button
            type="button"
            onClick={() => void downloadAll()}
            className={menuButtonClass({ tone: "neutral", size: "sm" })}
          >
            {t("solo.wrongCard.downloadAll", { count: reportCount })}
          </button>
          <button
            type="button"
            onClick={() => setConfirmingDelete(true)}
            className={menuButtonClass({ tone: "neutral", size: "sm" })}
          >
            {t("solo.wrongCard.deleteAll")}
          </button>
        </div>
      )}
      <ConfirmDialog
        open={confirmingDelete}
        title={t("solo.wrongCard.deleteTitle")}
        message={t("solo.wrongCard.deleteMessage")}
        confirmLabel={t("solo.wrongCard.deleteAll")}
        onConfirm={() => void deleteAll()}
        onCancel={() => setConfirmingDelete(false)}
      />
    </div>
  );
}

const FIELD_CLASS =
  "w-full rounded-[8px] border border-white/10 bg-black/20 px-3 py-2 text-sm text-white placeholder:text-slate-500 focus:border-indigo-400/50 focus:outline-none";
