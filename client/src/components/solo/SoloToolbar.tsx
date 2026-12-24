import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useParams } from "react-router";

import { useExitAfterConcede } from "../../hooks/useConcedeHandler";
import { keepActivationKeysLocal } from "../../hooks/useKeyboardShortcuts";
import { useRematch } from "../../hooks/useRematch";
import { markConceded } from "../../services/gamePersistence";
import { useGameStore } from "../../stores/gameStore";
import { useUiStore } from "../../stores/uiStore";
import { PopoverMenu, popoverMenuItemClass } from "../menu/PopoverMenu";
import { ConfirmDialog } from "../ui/ConfirmDialog";
import { TOOL_BUTTON } from "../table/tableTheme";
import { useSoloViewSwitch } from "../table/useSoloView";
import { SoloEventsDialog } from "./SoloEventsDialog";

/**
 * Throws the solo game on screen away and deals its deck again, with the same opponents and settings.
 * The old game is cleared first, as Concede clears it, so that no late save brings it back.
 */
function useNewShuffle(): () => void {
  const { id: gameId = null } = useParams<{ id: string }>();
  const dealAgain = useRematch("ai");
  const leaveGame = useExitAfterConcede(gameId, "game:solo.newShuffle.failed");
  return () => {
    if (gameId) markConceded(gameId);
    leaveGame(dealAgain);
  };
}

/** New shuffle in the opening-hand panel, where there is no game to lose yet. */
export function NewShuffleButton({ className }: { className: string }) {
  const { t } = useTranslation("game");
  const newShuffle = useNewShuffle();
  return (
    <button type="button" onClick={newShuffle} className={className}>
      {t("solo.newShuffle.button")}
    </button>
  );
}

/**
 * Solo practice's own actions, behind one chip among the board's status and mode chips.
 * It waits for the game: the page is marked as solo practice while a continued game still loads.
 */
export function SoloToolbar({ look = "chip" }: { look?: SoloMenuLook }) {
  const offered = useGameStore((s) => s.soloPractice && s.gameState !== null);
  return offered ? <SoloMenu look={look} /> : null;
}

/** A chip like the classic board's others, or a button in the table view's line of tools. */
type SoloMenuLook = "chip" | "tool";

function SoloMenu({ look }: { look: SoloMenuLook }) {
  const { t } = useTranslation("game");
  const viewSwitch = useSoloViewSwitch();
  const newShuffle = useNewShuffle();
  const openWrongCardDialog = useUiStore((s) => s.openWrongCardDialog);
  const hasEvents = useGameStore((s) => s.gameState?.derived?.scheduled_events !== undefined);
  const [asking, setAsking] = useState(false);
  const [eventsOpen, setEventsOpen] = useState(false);

  const pressNewShuffle = () => {
    const { gameState, waitingFor } = useGameStore.getState();
    // The engine names whose turn it is from the first turn on, not during the opening hands.
    const underWay = gameState?.derived?.turn !== undefined && waitingFor?.type !== "GameOver";
    if (underWay) setAsking(true);
    else newShuffle();
  };

  return (
    <>
      <PopoverMenu
        ariaLabel={t("solo.title")}
        menuWidthPx={200}
        matchTriggerScale
        ownsActivationKeys
        renderTrigger={({ ref, open, toggle }) => (
          <button
            ref={ref}
            type="button"
            data-solo-control=""
            aria-haspopup="menu"
            aria-expanded={open}
            onClick={toggle}
            onKeyDown={keepActivationKeysLocal}
            // The mode chips' shape: a 28px face in a target 44px tall, and 44px wide for a finger.
            // The margins keep the target from making a row of lower chips taller.
            className={look === "tool" ? TOOL_BUTTON : "group relative -my-2.5 h-11 w-9 shrink-0 rounded-[7px] focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-cyan-300 pointer-coarse:w-11"}
          >
            {look === "tool" ? t("solo.menu") : (
              <span className="pointer-events-none absolute inset-y-2 inset-x-0 flex items-center justify-center rounded-[7px] border border-white/10 bg-slate-950/90 text-[10px] font-semibold text-slate-300 transition-colors group-hover:text-white pointer-coarse:inset-x-1">
                {t("solo.menu")}
              </span>
            )}
          </button>
        )}
      >
        {(close, focusTrigger) => {
          const choose = (action: () => void) => () => {
            focusTrigger();
            action();
            close();
          };
          return (
            <>
              <button type="button" role="menuitem" onClick={choose(pressNewShuffle)} className={`${popoverMenuItemClass} min-h-11`}>
                <ShuffleIcon />
                {t("solo.newShuffle.button")}
              </button>
              {viewSwitch && (
                <button type="button" role="menuitem" onClick={choose(viewSwitch.switchView)} className={`${popoverMenuItemClass} min-h-11`}>
                  <RowsIcon />
                  {t(viewSwitch.to === "table" ? "solo.table.toTable" : "solo.table.toClassic")}
                </button>
              )}
              {hasEvents && (
                <button type="button" role="menuitem" onClick={choose(() => setEventsOpen(true))} className={`${popoverMenuItemClass} min-h-11`}>
                  <ClockIcon />
                  {t("solo.eventList.title")}
                </button>
              )}
              <button type="button" role="menuitem" onClick={choose(openWrongCardDialog)} className={`${popoverMenuItemClass} min-h-11`}>
                <FlagIcon />
                {t("solo.wrongCard.title")}
              </button>
            </>
          );
        }}
      </PopoverMenu>
      <ConfirmDialog
        open={asking}
        title={t("solo.newShuffle.title")}
        message={t("solo.newShuffle.message")}
        confirmLabel={t("solo.newShuffle.button")}
        onConfirm={() => {
          setAsking(false);
          newShuffle();
        }}
        onCancel={() => setAsking(false)}
      />
      <SoloEventsDialog open={eventsOpen} onClose={() => setEventsOpen(false)} />
    </>
  );
}

const ICON = {
  "aria-hidden": true,
  viewBox: "0 0 20 20",
  fill: "none",
  stroke: "currentColor",
  strokeWidth: 1.7,
  strokeLinecap: "round",
  strokeLinejoin: "round",
  className: "h-4 w-4 shrink-0",
} as const;

function ShuffleIcon() {
  return (
    <svg {...ICON}>
      <path d="M2.5 5.5h3l8 9h4" />
      <path d="M2.5 14.5h3l2.2-2.5M11.3 8l2.2-2.5h4" />
      <path d="m15 3 2.5 2.5L15 8M15 12l2.5 2.5L15 17" />
    </svg>
  );
}

function RowsIcon() {
  return (
    <svg {...ICON}>
      <rect x="2.5" y="4" width="15" height="4.5" rx="1" />
      <rect x="2.5" y="11.5" width="15" height="4.5" rx="1" />
    </svg>
  );
}

function ClockIcon() {
  return (
    <svg {...ICON}>
      <circle cx="10" cy="10" r="7" />
      <path d="M10 6v4l2.5 2" />
    </svg>
  );
}

function FlagIcon() {
  return (
    <svg {...ICON}>
      <path d="M5 3v14" />
      <path d="M5 4h9l-1.5 3L14 10H5" />
    </svg>
  );
}
