import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useParams } from "react-router";

import { useRematch } from "../../hooks/useRematch";
import { clearGame, markConceded } from "../../services/gamePersistence";
import { useGameStore } from "../../stores/gameStore";
import { useUiStore } from "../../stores/uiStore";
import { ConfirmDialog } from "../ui/ConfirmDialog";

const BUTTON_CLASS =
  "flex items-center gap-1 rounded-md bg-gray-800/80 px-2.5 py-1 text-[11px] font-medium text-gray-400 transition-colors hover:bg-gray-700/80 hover:text-gray-200";

/**
 * Starts this solo game over: the same deck, opponents and settings with a new shuffle. Once turns are
 * being played it asks first; until then, and when the game has ended, there is nothing to lose.
 */
export function NewShuffleButton({ className = BUTTON_CLASS }: { className?: string }) {
  const { t } = useTranslation("game");
  const { id: gameId } = useParams<{ id: string }>();
  const startAgain = useRematch("ai");
  const [asking, setAsking] = useState(false);

  const shuffle = () => {
    setAsking(false);
    if (gameId) {
      // The mark also stops a save that is still on its way from bringing the old game back.
      markConceded(gameId);
      void clearGame(gameId);
    }
    startAgain();
  };
  const press = () => {
    const { gameState, waitingFor } = useGameStore.getState();
    // The engine names whose turn it is from the first turn on, not during the opening hands.
    const underWay = gameState?.derived?.turn !== undefined && waitingFor?.type !== "GameOver";
    if (underWay) setAsking(true);
    else shuffle();
  };

  return (
    <>
      <button type="button" onClick={press} className={className}>
        <ShuffleIcon />
        {t("solo.newShuffle.button")}
      </button>
      <ConfirmDialog
        open={asking}
        title={t("solo.newShuffle.title")}
        message={t("solo.newShuffle.message")}
        confirmLabel={t("solo.newShuffle.button")}
        onConfirm={shuffle}
        onCancel={() => setAsking(false)}
      />
    </>
  );
}

/** Solo practice's two buttons, shown beside Undo. */
export function SoloToolbar() {
  const { t } = useTranslation("game");
  const soloPractice = useGameStore((s) => s.soloPractice);
  const openWrongCardDialog = useUiStore((s) => s.openWrongCardDialog);

  if (!soloPractice) return null;
  return (
    <div data-solo-toolbar="" className="flex gap-1">
      <NewShuffleButton />
      <button type="button" onClick={openWrongCardDialog} className={BUTTON_CLASS}>
        <FlagIcon />
        {t("solo.wrongCard.title")}
      </button>
    </div>
  );
}

function ShuffleIcon() {
  return (
    <svg aria-hidden viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth={1.7} strokeLinecap="round" strokeLinejoin="round" className="h-3 w-3 shrink-0">
      <path d="M2.5 5.5h3l8 9h4" />
      <path d="M2.5 14.5h3l2.2-2.5M11.3 8l2.2-2.5h4" />
      <path d="m15 3 2.5 2.5L15 8M15 12l2.5 2.5L15 17" />
    </svg>
  );
}

function FlagIcon() {
  return (
    <svg aria-hidden viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth={1.7} strokeLinecap="round" strokeLinejoin="round" className="h-3 w-3 shrink-0">
      <path d="M5 3v14" />
      <path d="M5 4h9l-1.5 3L14 10H5" />
    </svg>
  );
}
