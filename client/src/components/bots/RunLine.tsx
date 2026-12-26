import { RUN_LINES } from "./runLines";

/** The panel behind the lines, for the ring that keeps a point apart from the line it lies on. */
const PANEL = "#0c111d";

export function RunPoint({ index, x, y }: { index: number; x: number; y: number }) {
  const { color, point } = RUN_LINES[index];
  const look = { fill: color, stroke: PANEL, strokeWidth: 1.5, "data-point": "" };
  return point === "circle"
    ? <circle cx={x} cy={y} r={4.5} {...look} />
    : <rect x={x - 4} y={y - 4} width={8} height={8} {...look} />;
}

/** The line of a run, to stand beside its name. */
export function RunLineSample({ index }: { index: number }) {
  const { color, dash } = RUN_LINES[index];
  return (
    <svg aria-hidden="true" width="36" height="12" className="shrink-0">
      <path d="M1 6H35" stroke={color} strokeWidth={2} strokeDasharray={dash} strokeLinecap="round" />
      <RunPoint index={index} x={18} y={6} />
    </svg>
  );
}
