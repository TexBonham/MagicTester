import type { Ending } from "../../services/botRuns";

/** Which games the list shows. */
export const GAME_FILTERS = ["all", "won", "noWin", "ownCards", "problems"] as const;
export type GameFilter = (typeof GAME_FILTERS)[number];

export const FILTER_OF = {
  Won: "won",
  LostToOwnCards: "ownCards",
  TurnLimit: "noWin",
  Stalled: "problems",
  Crashed: "problems",
} as const satisfies Record<Ending["type"], GameFilter>;

/** A game in the list of a run, as it was shown when the player went to watch it. */
export interface GamePlace {
  run: string;
  game: number;
  filter: GameFilter;
}

/** What the address of results carries: where the player was in them. */
export interface ResultsState {
  place: GamePlace;
}

/** What a link to a game carries: the results it was opened from, of one run or of two, and the place there. */
export interface ReplayLinkState extends ResultsState {
  results: string;
}
