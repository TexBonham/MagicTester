import { useEffect, useRef, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";

import { useLasting } from "../../hooks/useLasting";
import { replayPosition, useReplayStore } from "../../stores/replayStore";

const SPEED_OPTIONS = [0.5, 1, 2, 4, 8];

/** The slider has stopped when it hasn't moved for so long. */
const STOPPED_MS = 150;
/** A step that takes longer than this gets a word. */
const MOMENT_MS = 400;

const STEP = "rounded bg-white/10 px-2 py-1 hover:bg-white/20 disabled:opacity-40";

const LOOKS = {
  bar: "flex w-full flex-col gap-2 border-t border-white/10 bg-black/70 px-4 py-3 backdrop-blur",
  box: "flex flex-none flex-col gap-3 rounded-md border-2 border-table-edge bg-table-panel p-3.5",
} as const;

interface ReplayControlsProps {
  /** A bar below the classic board, or a box among those of the table view. */
  look?: keyof typeof LOOKS;
  /** What else belongs into the box, at its end. */
  children?: ReactNode;
}

/**
 * Scrubber + playback transport for the Replay Viewer. Reads/drives
 * `useReplayStore` exclusively — it never touches `useGameStore` directly,
 * `replayStore.seek` is the only thing that mirrors a reconstructed state
 * into the shared game store the board renders from.
 */
export function ReplayControls({ look = "bar", children }: ReplayControlsProps) {
  const { t } = useTranslation("replay");

  const position = useReplayStore(replayPosition);
  const busy = useReplayStore((s) => s.goal !== null);
  const working = useLasting(busy, MOMENT_MS);
  const totalActions = useReplayStore((s) => s.totalActions);
  const isPlaying = useReplayStore((s) => s.isPlaying);
  const playbackSpeed = useReplayStore((s) => s.playbackSpeed);
  const error = useReplayStore((s) => s.error);
  const turnSteps = useReplayStore((s) => s.turnSteps);
  const seek = useReplayStore((s) => s.seek);
  const stepBackward = useReplayStore((s) => s.stepBackward);
  const stepForward = useReplayStore((s) => s.stepForward);
  const previousTurn = useReplayStore((s) => s.previousTurn);
  const nextTurn = useReplayStore((s) => s.nextTurn);
  const play = useReplayStore((s) => s.play);
  const pause = useReplayStore((s) => s.pause);
  const setSpeed = useReplayStore((s) => s.setSpeed);

  // Where the slider is while it moves. The engine is asked only for where it stops, as each step can take a while.
  const [dragged, setDragged] = useState<number | null>(null);
  const stopped = useRef<ReturnType<typeof setTimeout>>(undefined);
  useEffect(() => () => clearTimeout(stopped.current), []);
  const drag = (to: number) => {
    setDragged(to);
    clearTimeout(stopped.current);
    stopped.current = setTimeout(() => {
      setDragged(null);
      void seek(to);
    }, STOPPED_MS);
  };
  const currentIndex = dragged ?? position;

  return (
    <section aria-label={t("controls.label")} aria-busy={busy} className={LOOKS[look]}>
      {error && (
        <p className="text-xs text-red-400" role="alert">
          {t("controls.seekError", { message: error })}
        </p>
      )}
      <input
        type="range"
        min={0}
        max={Math.max(totalActions, 0)}
        value={currentIndex}
        onChange={(e) => drag(Number(e.target.value))}
        className="w-full accent-amber-400"
        aria-label={t("controls.actionOf", { current: currentIndex, total: totalActions })}
      />
      <div className="flex flex-wrap items-center justify-between gap-3 text-sm text-slate-200">
        <div className="flex flex-wrap items-center gap-2">
          <button
            type="button"
            onClick={() => void stepBackward()}
            disabled={currentIndex <= 0}
            className={STEP}
            aria-label={t("controls.stepBack")}
          >
            «
          </button>
          <button
            type="button"
            onClick={() => (isPlaying ? pause() : play())}
            className="rounded bg-amber-500/90 px-3 py-1 font-semibold text-black hover:bg-amber-400"
          >
            {isPlaying ? t("controls.pause") : t("controls.play")}
          </button>
          <button
            type="button"
            onClick={() => void stepForward()}
            disabled={currentIndex >= totalActions}
            className={STEP}
            aria-label={t("controls.stepForward")}
          >
            »
          </button>
          {turnSteps.length > 0 && (
            // One unit, so that in a narrow place both go to the next line.
            <div className="flex items-center gap-2">
              <button type="button" onClick={() => void previousTurn()} disabled={currentIndex <= 0} className={STEP}>
                {t("controls.previousTurn")}
              </button>
              <button
                type="button"
                onClick={() => void nextTurn()}
                disabled={currentIndex >= turnSteps[turnSteps.length - 1]}
                className={STEP}
              >
                {t("controls.nextTurn")}
              </button>
            </div>
          )}
        </div>

        <span className="tabular-nums text-slate-400">
          {!working && t("controls.actionOf", { current: currentIndex, total: totalActions })}
          <span role="status">{working && t("controls.working")}</span>
        </span>

        <label className="flex items-center gap-2 text-slate-400">
          {t("controls.speed")}
          <select
            value={playbackSpeed}
            onChange={(e) => setSpeed(Number(e.target.value))}
            className="rounded bg-white/10 px-1.5 py-1 text-slate-100"
          >
            {SPEED_OPTIONS.map((speed) => (
              <option key={speed} value={speed}>
                {t("controls.speedValue", { value: speed })}
              </option>
            ))}
          </select>
        </label>
      </div>
      {children}
    </section>
  );
}
