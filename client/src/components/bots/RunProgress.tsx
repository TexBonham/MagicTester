import type { TFunction } from "i18next";
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { RunRefusedError, type RunHeader, type RunProblem } from "../../services/botRuns";
import { MenuPanel } from "../menu/MenuShell";
import { menuButtonClass } from "../menu/buttonStyles";
import { SoloNotice } from "../solo/SoloCardCheck";

function timeLeft(t: TFunction<"game">, seconds: number | null): string {
  if (seconds === null) return t("bots.progress.timeUnknown");
  if (seconds < 60) return t("bots.progress.underAMinute");
  const minutes = Math.round(seconds / 60);
  return minutes < 60
    ? t("bots.progress.minutesLeft", { count: minutes })
    : t("bots.progress.hoursLeft", { hours: Math.floor(minutes / 60), minutes: minutes % 60 });
}

/** Why the run goes on although it was to stop. */
const STOP_REFUSED = {
  StillRunning: "bots.progress.playedElsewhere",
  Unreadable: "bots.cantRead",
} as const satisfies Record<RunProblem, string>;

interface RunProgressProps {
  run: RunHeader;
  /** Whether the keyboard goes here, as the button that started the run can't be used any more. It stays where the
   *  player has gone in the meantime. */
  takesFocus: boolean;
  /** Told that this is done, so that the keyboard isn't taken a second time. */
  onFocusTaken: () => void;
  onStop: () => Promise<void>;
}

/** The run that goes on: how far it is, how long it still takes, and Stop. It speaks only when it is read. */
export function RunProgress({ run, takesFocus, onFocusTaken, onStop }: RunProgressProps) {
  const { t } = useTranslation("game");
  const [stop, setStop] = useState<"ready" | "asked" | "failed" | RunProblem>("ready");
  const headingRef = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    if (!takesFocus) return;
    const at = document.activeElement;
    if (!at || at === document.body || at.matches(":disabled")) headingRef.current?.focus();
    onFocusTaken();
  }, [onFocusTaken, takesFocus]);

  const { finished, games } = run;
  const loading = run.state === "LoadingCards";
  const reached = loading ? t("bots.progress.loadingCards") : t("bots.progress.game", { finished, games });
  const askToStop = async () => {
    setStop("asked");
    try {
      await onStop();
    } catch (error) {
      setStop(error instanceof RunRefusedError ? error.reason : "failed");
    }
  };

  return (
    <MenuPanel className="flex w-full flex-col gap-3 px-4 py-4">
      <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-2">
        <h2 ref={headingRef} tabIndex={-1} className="min-w-0 text-base font-semibold break-words text-white outline-none">
          {run.deck_name}
        </h2>
        <button
          type="button"
          onClick={() => void askToStop()}
          disabled={stop === "asked"}
          className={menuButtonClass({ tone: "neutral", size: "sm", disabled: stop === "asked" })}
        >
          {stop === "asked" ? t("bots.progress.stopping") : t("bots.progress.stop")}
        </button>
      </div>
      <div
        role="progressbar"
        aria-label={run.deck_name}
        aria-valuemin={0}
        aria-valuemax={games}
        // Without a value the bar says that it can't tell yet.
        aria-valuenow={loading ? undefined : finished}
        aria-valuetext={reached}
        className="h-2 w-full overflow-hidden rounded-full bg-white/10"
      >
        <div className="h-full rounded-full bg-emerald-400/80" style={{ width: `${(100 * finished) / games}%` }} />
      </div>
      <p className="flex flex-wrap justify-between gap-x-4 text-sm text-slate-200 tabular-nums">
        <span>{reached}</span>
        {!loading && <span>{timeLeft(t, run.seconds_left)}</span>}
      </p>
      <p className="text-xs leading-5 text-slate-400">{t("bots.progress.note")}</p>
      {stop !== "ready" && stop !== "asked" && (
        <SoloNotice>{stop === "failed" ? t("bots.progress.stopFailed") : t(STOP_REFUSED[stop])}</SoloNotice>
      )}
    </MenuPanel>
  );
}
