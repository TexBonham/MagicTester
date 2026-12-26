import { useState } from "react";
import { useTranslation } from "react-i18next";

import { useElementWidth } from "../../hooks/useElementWidth";
import { useNumberFormats } from "../../hooks/useNumberFormats";
import type { RunResults } from "../../services/botRuns";
import { MoreButton, ResultSection } from "./ResultParts";
import { RunLineSample, RunPoint } from "./RunLine";
import { RUN_LINES } from "./runLines";

const HEIGHT = 260;
const ROOM = { top: 12, right: 14, bottom: 42, left: 44 };
const SHARES = [0, 25, 50, 75, 100];
/** Every fifth turn has its number, and the first. */
const isNumbered = (turn: number) => turn === 1 || turn % 5 === 0;

interface WinsByTurnProps {
  runs: readonly RunResults[];
  /** What each run is called; with one run there is nothing to tell apart. */
  names: readonly string[];
}

/** How many of its games a run has won by each turn: a line for each run, and the same as a table. */
export function WinsByTurn({ runs, names }: WinsByTurnProps) {
  const { t } = useTranslation("game");
  const { share } = useNumberFormats();
  const [width, measure] = useElementWidth(720);
  const [pointedAt, setPointedAt] = useState<number | null>(null);
  const [showsNumbers, setShowsNumbers] = useState(false);

  const turns = Array.from({ length: Math.max(...runs.map(({ summary }) => summary.won_by_turn.length)) }, (_, i) => i + 1);
  const wonBy = ({ header, summary }: RunResults, turn: number) =>
    turn > summary.won_by_turn.length ? "–" : share(summary.won_by_turn[turn - 1], header.counted);
  const plot = { width: width - ROOM.left - ROOM.right, height: HEIGHT - ROOM.top - ROOM.bottom };
  const step = plot.width / turns.length;
  const x = (turn: number) => ROOM.left + step * (turn - 0.5);
  const y = (part: number) => ROOM.top + plot.height * (1 - part);
  const several = runs.length > 1;

  return (
    <ResultSection title={t("bots.results.chart.title")}>
      <div
        ref={measure}
        className="relative w-full"
        // A finger is gone at once; what it asked for stays until it points at another turn.
        onPointerLeave={(event) => event.pointerType !== "touch" && setPointedAt(null)}
      >
        <svg aria-hidden="true" width={width} height={HEIGHT} className="block max-w-full text-[11px] tabular-nums">
          {SHARES.map((part) => (
            <g key={part}>
              <line x1={ROOM.left} x2={width - ROOM.right} y1={y(part / 100)} y2={y(part / 100)} className="stroke-white/10" />
              <text x={ROOM.left - 8} y={y(part / 100)} textAnchor="end" dominantBaseline="middle" className="fill-slate-400">
                {share(part, 100)}
              </text>
            </g>
          ))}
          {turns.filter(isNumbered).map((turn) => (
            <text key={turn} x={x(turn)} y={HEIGHT - ROOM.bottom + 18} textAnchor="middle" className="fill-slate-400">{turn}</text>
          ))}
          <text x={ROOM.left + plot.width / 2} y={HEIGHT - 6} textAnchor="middle" className="fill-slate-400">
            {t("bots.results.chart.turns")}
          </text>
          {pointedAt !== null && (
            <line x1={x(pointedAt)} x2={x(pointedAt)} y1={ROOM.top} y2={y(0)} className="stroke-white/30" />
          )}
          {runs.map(({ header, summary }, index) => {
            const points = summary.won_by_turn.map((won, i) => ({ x: x(i + 1), y: y(won / Math.max(header.counted, 1)) }));
            const { color, dash } = RUN_LINES[index];
            return (
              <g key={header.id}>
                <path
                  data-run-line=""
                  d={points.map((point, i) => `${i === 0 ? "M" : "L"}${point.x} ${point.y}`).join("")}
                  fill="none" stroke={color} strokeWidth={2} strokeDasharray={dash} strokeLinecap="round" strokeLinejoin="round"
                />
                {points.map((point, i) => <RunPoint key={i} index={index} {...point} />)}
              </g>
            );
          })}
          {turns.map((turn) => (
            <rect
              key={turn} data-turn={turn} x={x(turn) - step / 2} y={0} width={step} height={HEIGHT} fill="transparent"
              onPointerEnter={() => setPointedAt(turn)}
            />
          ))}
        </svg>
        {pointedAt !== null && (
          <div
            data-chart-tip=""
            className="pointer-events-none absolute top-1 z-10 flex max-w-56 flex-col gap-1 rounded-[8px] border border-white/15 bg-slate-950/95 px-3 py-2 text-xs text-slate-300 shadow-lg"
            // On the side of the line where there is more room.
            style={pointedAt > turns.length / 2 ? { right: width - x(pointedAt) + 10 } : { left: x(pointedAt) + 10 }}
          >
            <span>{t("bots.results.chart.turn", { turn: pointedAt })}</span>
            {runs.map((run, index) => (
              <span key={run.header.id} className="flex items-center gap-2">
                {several && <RunLineSample index={index} />}
                <strong className="text-sm text-white tabular-nums">{wonBy(run, pointedAt)}</strong>
                <span>{several ? names[index] : t("bots.results.chart.won")}</span>
              </span>
            ))}
          </div>
        )}
      </div>
      <MoreButton expanded={showsNumbers} onClick={() => setShowsNumbers(!showsNumbers)}>
        {t(showsNumbers ? "bots.results.chart.hideNumbers" : "bots.results.chart.showNumbers")}
      </MoreButton>
      {showsNumbers && (
        <div className="overflow-x-auto">
          <table className="w-full max-w-xl text-left text-sm text-slate-200 tabular-nums">
            <thead className="text-xs text-slate-400">
              <tr>
                <th scope="col" className="py-1 pr-4 align-bottom font-medium">{t("bots.results.turn")}</th>
                {runs.map(({ header }, index) => (
                  <th key={header.id} scope="col" className="py-1 pr-4 align-bottom font-medium">
                    {several ? names[index] : t("bots.results.chart.gamesWon")}
                  </th>
                ))}
              </tr>
            </thead>
            <tbody className="divide-y divide-white/8">
              {turns.map((turn) => (
                <tr key={turn}>
                  <th scope="row" className="py-1 pr-4 font-normal">{turn}</th>
                  {runs.map((run) => <td key={run.header.id} className="py-1 pr-4">{wonBy(run, turn)}</td>)}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </ResultSection>
  );
}
