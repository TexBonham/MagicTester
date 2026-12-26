/** The address of a run's results; with a second run, of the two compared. */
export function runAddress(first: string, second?: string): string {
  const runs = second === undefined ? [first] : [first, second];
  return `/bots?${new URLSearchParams(runs.map((id) => ["run", id]))}`;
}

/** The address of one game of a run in the replay viewer. */
export function gameAddress(run: string, game: number): string {
  return `/replay?${new URLSearchParams({ run, game: String(game) })}`;
}

/** What a link to a game carries: the results it was opened from, of one run or of two. */
export interface ReplayLinkState {
  results: string;
}
