// `id` is the engine difficulty enum; display labels are translated at render
// via `t("aiDifficulty.levels.<id>")` (menu namespace) — not stored here.
//
// cEDH is intentionally absent from this list. It is a table-wide property
// toggled via `cedhMode` (preferencesStore), NOT a per-seat difficulty —
// selecting it per-seat used to cascade-lock every opponent to cEDH. The engine
// still receives the "CEDH" difficulty string for every seat when cEDH mode is
// on (mapped at game start via `effectiveAiDifficulty`), so `AIDifficulty` keeps
// "CEDH" as a valid engine-contract value even though it is not selectable here.
//
// Passive is absent for the same reason: it is what solo practice gives all of
// its opponents (see `services/soloPractice`), not a level a player picks per seat.
export const AI_DIFFICULTIES = [
  { id: "VeryEasy" },
  { id: "Easy" },
  { id: "Medium" },
  { id: "Hard" },
  { id: "VeryHard" },
] as const;

/** The user-selectable per-seat difficulty levels (excludes table-wide cEDH and solo practice's Passive). */
export type SelectableAiDifficulty = (typeof AI_DIFFICULTIES)[number]["id"];

/** The engine difficulty of a solo practice opponent, which plays lands and otherwise does nothing. */
export const PASSIVE_DIFFICULTY = "Passive";

/** Engine difficulty contract: the selectable levels, the table-wide "CEDH"
 *  value every seat receives when cEDH mode is enabled, and "Passive", which
 *  every solo practice opponent receives. */
export type AIDifficulty = SelectableAiDifficulty | "CEDH" | typeof PASSIVE_DIFFICULTY;

export const DEFAULT_AI_DIFFICULTY: AIDifficulty = "Medium";

export function isAiDifficulty(value: string): value is AIDifficulty {
  return value === "CEDH" || value === PASSIVE_DIFFICULTY || AI_DIFFICULTIES.some(({ id }) => id === value);
}
