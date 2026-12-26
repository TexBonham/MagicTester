/** How each of two runs is drawn, wherever it appears: by color, dash and shape of the points. The colors are checked
 *  for contrast against the panel, and against each other for color blindness. */
export const RUN_LINES = [
  { color: "#338ced", dash: undefined, point: "circle" },
  { color: "#e76624", dash: "2 5", point: "square" },
] as const;

/** For games that weren't won, which are no run of their own. */
export const QUIET_BAR = "#64748b";
