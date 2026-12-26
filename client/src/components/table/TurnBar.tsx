import type { ParseKeys } from "i18next";
import { memo } from "react";
import { useTranslation } from "react-i18next";

import type { PhaseStopScope } from "../../adapter/types.ts";
import { usePerspectivePlayerId } from "../../hooks/usePlayerId.ts";
import { useSpectatorMode } from "../../hooks/useSpectatorMode.ts";
import { useGameStore } from "../../stores/gameStore.ts";
import { usePreferencesStore } from "../../stores/preferencesStore.ts";
import { usePhaseStopCycle } from "../controls/PhaseStopBar.tsx";
import { DayNightBadge } from "../hud/HudBadges.tsx";
import { EDGE, FOCUS_RING } from "./tableTheme.ts";
import { STEPS, useGameBegun, useTurnText, type Step, type StepName } from "./turnSteps.ts";

const COMBAT: ReadonlySet<StepName> = new Set(["attack", "block", "damage"]);

const STOP_TEXT = {
  AllTurns: "phaseStop.scopeAllTurns",
  OwnTurn: "phaseStop.scopeOwnTurn",
  OpponentsTurns: "phaseStop.scopeOpponentsTurns",
} as const satisfies Record<PhaseStopScope, ParseKeys<"game">>;

/** Whose turn it is, day or night in a game that has them, which step, and where the game stops for the player. */
export const TurnBar = memo(function TurnBar() {
  const { t } = useTranslation("game");
  const begun = useGameBegun();
  const phase = useGameStore((s) => s.gameState?.phase);
  const viewer = usePerspectivePlayerId();
  const viewersTurn = useGameStore((s) => s.gameState?.active_player === viewer);
  return (
    <nav aria-label={t("solo.table.turn.title")} className="flex h-10 flex-none items-stretch gap-3.5">
      <div className="flex w-44 flex-none items-center gap-2 text-base/[1.35] font-semibold max-[1400px]:w-36">
        <span className="min-w-0"><TurnName /></span>
        <DayNightBadge />
      </div>
      <ol className="grid min-w-0 flex-1 grid-cols-9 gap-[3px]">
        {STEPS.map((step) => (
          <li key={step.name} className="flex min-w-0">
            <StepTile step={step} now={begun && step.phases.some((member) => member === phase)} viewersTurn={viewersTurn} />
          </li>
        ))}
      </ol>
    </nav>
  );
});

function TurnName() {
  return useTurnText();
}

interface StepTileProps {
  step: Step;
  now: boolean;
  viewersTurn: boolean;
}

function StepTile({ step, now, viewersTurn }: StepTileProps) {
  const { t } = useTranslation("game");
  const watching = useSpectatorMode();
  const name = t(`solo.table.steps.${step.name}`);
  const color = !viewersTurn ? EDGE.aimed : COMBAT.has(step.name) ? EDGE.attacking : EDGE.usable;
  const look = {
    className: `relative flex min-w-0 flex-1 items-center justify-center rounded px-0.5 text-center text-[13px]/[1.1] hyphens-auto [overflow-wrap:anywhere] max-[1400px]:font-table-card ${
      now ? "font-semibold text-table-page" : "bg-table-step font-medium text-table-step-ink"
    }`,
    style: now ? { background: color } : undefined,
    "aria-current": now ? "step" as const : undefined,
  };
  // Nobody can do anything in the untap step, so the game never stops there. Nor does it stop for who only watches: a
  // stop set in a replay would hold up the player's own next game.
  if (step.name === "untap" || watching) return <span {...look}>{name}</span>;
  return <StopButton step={step} name={name} look={look} />;
}

function StopButton({ step, name, look }: { step: Step; name: string; look: React.ComponentProps<"button"> }) {
  const { t } = useTranslation("game");
  // A stop that the classic board set in another of the step's halves is the one that shows, and that a click changes.
  const phase = usePreferencesStore((s) =>
    step.phases.find((member) => s.phaseStops.some((stop) => stop.phase === member)) ?? step.phases[0]);
  const { stop, cyclePhase } = usePhaseStopCycle(phase);
  const stopText = stop ? t(STOP_TEXT[stop.scope]) : t("solo.table.noStop");
  return (
    <button
      type="button"
      {...look}
      onClick={cyclePhase}
      aria-pressed={stop !== undefined}
      aria-label={t("solo.table.stepName", { step: name, stop: stopText })}
      title={stopText}
      className={`${look.className} cursor-pointer ${FOCUS_RING}`}
    >
      {name}
      {stop && <span data-stop-dot="" aria-hidden className="absolute right-1.5 top-1.5 size-2 rounded-full bg-current" />}
    </button>
  );
}
