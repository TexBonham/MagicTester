import { useCallback, useEffect, useRef, useState, type ReactNode, type RefObject } from "react";
import { useTranslation } from "react-i18next";
import { useLocation, useNavigate, useSearchParams } from "react-router";

import { useAudioContext } from "../audio/useAudioContext";
import { GameBoard } from "../components/board/GameBoard";
import { SchemesDialog } from "../components/board/SchemesDialog";
import type { ReplayLinkState, ResultsState } from "../components/bots/gamePlace";
import { runAddress } from "../components/bots/runAddress";
import { GameLogPanel } from "../components/log/GameLogPanel";
import { GameCardPreview } from "../components/card/GameCardPreview";
import { MobileHandDrawer } from "../components/hand/MobileHandDrawer";
import { PlayerHand } from "../components/hand/PlayerHand";
import { OpponentHud } from "../components/hud/OpponentHud";
import { PlayerHud } from "../components/hud/PlayerHud";
import { DialogHost } from "../components/modal/DialogHost";
import { ReplayControls } from "../components/replay/ReplayControls";
import { TableView } from "../components/table/TableView";
import { useTableFits } from "../components/table/useSoloView";
import { ZoneViewer } from "../components/zone/ZoneViewer";
import { ScreenChrome } from "../components/chrome/ScreenChrome";
import { MenuParticles } from "../components/menu/MenuParticles";
import { MenuPanel } from "../components/menu/MenuShell";
import { menuButtonClass } from "../components/menu/buttonStyles";
import { useReplayStore } from "../stores/replayStore";
import { useGameStore } from "../stores/gameStore";
import { usePreferencesStore } from "../stores/preferencesStore";
import { useIsMobile } from "../hooks/useIsMobile";
import { useRunReplay, type WatchFailure, type WatchedGame } from "../hooks/useRunReplay";
import { useUiStore } from "../stores/uiStore";
import { getSeatCount, resolveMultiplayerBoardLayout } from "../viewmodel/gameStateView";

/**
 * Stand-alone replay viewer. Deliberately does NOT use `GameProvider` /
 * `GamePage`'s full chrome (multiplayer dialogs, animation overlays, action
 * UI) — those are built for live, interactive games. This page renders the
 * same `GameBoard` component a live game does (it reads from the shared
 * `useGameStore` directly, no props needed) in read-only "spectate" mode —
 * see `stores/replayStore.ts` — plus a scrubber/playback transport.
 *
 * With `run` and `game` in the address it shows that game of a run of bot
 * games (Watch), in the player's view for solo games, and leads back to the
 * results.
 */
export function ReplayPage() {
  const { t } = useTranslation(["replay", "game"]);
  const navigate = useNavigate();
  const location = useLocation();
  const watched = useWatchedGame();
  const { failure, takesLong, matches, tryAgain } = useRunReplay(watched);
  useAudioContext("menu");

  const fileInputRef = useRef<HTMLInputElement>(null);
  const [pickerError, setPickerError] = useState<string | null>(null);

  const isLoading = useReplayStore((s) => s.isLoading);
  const storeError = useReplayStore((s) => s.error);
  const loadReplay = useReplayStore((s) => s.loadReplay);
  const unload = useReplayStore((s) => s.unload);
  const isLoaded = useReplayStore((s) => s.adapter !== null);
  const multiplayerBoardLayout = usePreferencesStore((s) => s.multiplayerBoardLayout);
  const isMobile = useIsMobile();
  const gameState = useGameStore((s) => s.gameState);
  const effectiveMultiplayerBoardLayout = resolveMultiplayerBoardLayout(
    multiplayerBoardLayout,
    getSeatCount(gameState),
    isMobile,
  );

  useEffect(() => unload, [unload]);

  const handleFileChosen = useCallback(
    async (file: File) => {
      setPickerError(null);
      try {
        const text = await file.text();
        await loadReplay(text);
      } catch (err) {
        setPickerError(err instanceof Error ? err.message : String(err));
      }
    },
    [loadReplay],
  );

  // Without a link that says where it came from, the way back leads to the game in the results of its run.
  const cameFrom = location.state as ReplayLinkState | null;
  const watchedRun = watched?.run, watchedNumber = watched?.number;
  const backLabel = watched ? t("viewer.backToResults") : t("viewer.backToMenu");
  const handleBack = useCallback(() => {
    unload();
    if (watchedRun === undefined || watchedNumber === undefined) {
      navigate("/");
      return;
    }
    const place = cameFrom?.place ?? { run: watchedRun, game: watchedNumber, filter: "all" };
    navigate(cameFrom?.results ?? runAddress(watchedRun), { state: { place } satisfies ResultsState });
  }, [unload, navigate, cameFrom, watchedRun, watchedNumber]);

  const hasLog = useReplayStore((s) => s.hasLog);
  const logOpen = useUiStore((s) => s.logPanelOpen);
  const openLog = useUiStore((s) => s.setLogPanelOpenByUser);
  const soloView = usePreferencesStore((s) => s.soloView);
  const tableFits = useTableFits();

  if (watched && !isLoaded) {
    return <WatchedGameLoading game={watched} failure={failure} takesLong={takesLong} onTryAgain={tryAgain} onBack={handleBack} />;
  }

  if (!isLoaded) {
    return (
      <div className="menu-scene relative flex min-h-screen flex-col overflow-hidden">
        <MenuParticles />
        <ScreenChrome onBack={() => navigate("/")} />
        <div className="menu-scene__vignette" />
        <div className="relative z-10 flex min-h-0 flex-1 flex-col px-4 pt-16 pb-6 sm:px-8">
          <MenuPanel className="flex min-h-0 flex-1 flex-col gap-4">
            <div>
              <p className="text-[0.68rem] uppercase tracking-[0.22em] text-slate-500">
                {t("viewer.eyebrow")}
              </p>
              <h1 className="text-2xl font-semibold text-white">{t("viewer.title")}</h1>
            </div>

            {isLoading && <p className="text-sm text-slate-400">{t("viewer.loading")}</p>}
            {(pickerError || storeError) && (
              <p className="text-sm text-red-300">
                {pickerError ?? storeError ?? t("viewer.errorGeneric")}
              </p>
            )}

            <input
              ref={fileInputRef}
              type="file"
              accept=".json,application/json"
              className="hidden"
              onChange={(e) => {
                const file = e.target.files?.[0];
                e.target.value = "";
                if (file) void handleFileChosen(file);
              }}
            />
            <button
              type="button"
              className={menuButtonClass({ tone: "amber", size: "sm" })}
              onClick={() => fileInputRef.current?.click()}
              disabled={isLoading}
            >
              {t("viewer.chooseFile")}
            </button>

            <button
              type="button"
              className={menuButtonClass({ tone: "neutral", size: "sm" })}
              onClick={() => navigate("/")}
            >
              {t("viewer.backToMenu")}
            </button>
          </MenuPanel>
        </div>
      </div>
    );
  }

  const note = matches === "Different" && <p className="text-xs text-amber-200">{t("viewer.wentDifferently")}</p>;

  if (watched && soloView === "table" && tableFits) {
    return (
      <ReplayTable>
        {note}
        <button type="button" onClick={handleBack} className={menuButtonClass({ tone: "neutral", size: "xs", className: "self-start" })}>
          {backLabel}
        </button>
      </ReplayTable>
    );
  }

  return (
    <div className="relative flex h-screen min-h-0 flex-col bg-gray-950">
      {/* A watched game has the opponents' life at the top of the board, so there these have a line of their own. */}
      <div className={`z-40 flex gap-2 ${watched ? "px-3 pt-2" : "absolute left-3 top-3"}`}>
        <button
          type="button"
          onClick={handleBack}
          className="rounded bg-black/60 px-3 py-1.5 text-xs font-semibold text-white hover:bg-black/80"
        >
          {backLabel}
        </button>
        {hasLog && !logOpen && (
          <button
            type="button"
            onClick={() => openLog(true)}
            className="rounded bg-black/60 px-3 py-1.5 text-xs font-semibold text-white hover:bg-black/80"
          >
            {t("viewer.log")}
          </button>
        )}
      </div>
      <div className="relative z-10 flex min-h-0 flex-1 flex-col lg:flex-row">
        <div className="flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden">
          <GameBoard
            effectiveMultiplayerBoardLayout={effectiveMultiplayerBoardLayout}
            oppHud={watched ? <OpponentHud /> : undefined}
            playerHud={watched ? <PlayerHud /> : undefined}
          />
          {watched && <PlayerHand />}
        </div>
        {hasLog && <GameLogPanel />}
        {watched && <GameCardPreview />}
      </div>
      {watched && <MobileHandDrawer />}
      <ReplayControls>{note}</ReplayControls>
      {/* The board's Archenemy panel opens this viewer; it mounts inside a
          DialogHost (anchored only while open, since a replay never acts on a
          prompt) as on the game page. */}
      <DialogHost viewers={<SchemesDialog />}>{null}</DialogHost>
    </div>
  );
}

/** The game that the address names, or null for a file that the player chooses. */
function useWatchedGame(): WatchedGame | null {
  const [searchParams] = useSearchParams();
  const run = searchParams.get("run");
  const number = Number(searchParams.get("game"));
  return run !== null && Number.isInteger(number) && number > 0 ? { run, number } : null;
}

/** The other reasons stay what they are, however often the player tries, or the program is still at it. */
const MAY_CHANGE: ReadonlySet<WatchFailure> = new Set(["closed", "failed"]);

interface WatchedGameLoadingProps {
  game: WatchedGame;
  failure: WatchFailure | null;
  takesLong: boolean;
  onTryAgain: () => void;
  onBack: () => void;
}

/** While the program plays the game again, or when it can't. */
function WatchedGameLoading({ game, failure, takesLong, onTryAgain, onBack }: WatchedGameLoadingProps) {
  const { t } = useTranslation(["replay", "game"]);
  const reason = {
    closed: t("game:bots.closed"),
    tooLong: t("viewer.tooLong"),
    otherBuild: t("viewer.otherBuild"),
    noSuchGame: t("viewer.noSuchGame", { number: game.number }),
    unreadable: t("game:bots.cantRead"),
    failed: t("viewer.playFailed"),
  };
  return (
    <div className="menu-scene relative flex min-h-screen flex-col items-center justify-center px-4">
      <div className="menu-scene__vignette" />
      <MenuPanel className="relative z-10 flex w-full max-w-md flex-col gap-4">
        <h1 className="text-xl font-semibold text-white">{t("viewer.game", { number: game.number })}</h1>
        {failure === null
          ? (
            <p role="status" className="text-sm text-slate-200">
              {takesLong ? t("viewer.takesLong") : t("viewer.playingAgain", { number: game.number })}
            </p>
          )
          : <p role="alert" className="text-sm text-amber-200">{reason[failure]}</p>}
        <div className="flex flex-wrap gap-2">
          {failure !== null && MAY_CHANGE.has(failure) && (
            <button type="button" onClick={onTryAgain} className={menuButtonClass({ tone: "emerald", size: "sm" })}>
              {t("viewer.tryAgain")}
            </button>
          )}
          <button type="button" onClick={onBack} className={menuButtonClass({ tone: "neutral", size: "sm" })}>
            {t("viewer.backToResults")}
          </button>
        </div>
      </MenuPanel>
    </div>
  );
}

type OpenZone = { zone: "graveyard" | "exile" | "library"; playerId: number; launcher: RefObject<HTMLButtonElement | null> };

/** The replay as a table, with the controls where the decision stands in a game. */
function ReplayTable({ children }: { children: ReactNode }) {
  const [open, setOpen] = useState<OpenZone | null>(null);
  return (
    <div className="h-screen">
      <TableView
        replayControls={<ReplayControls look="box">{children}</ReplayControls>}
        onViewZone={(zone, playerId, launcher) => setOpen({ zone, playerId, launcher: { current: launcher ?? null } })}
      />
      {open && (
        <ZoneViewer zone={open.zone} playerId={open.playerId} onClose={() => setOpen(null)} returnFocusRef={open.launcher} />
      )}
    </div>
  );
}
