/** The address of a run's results; with a second run, of the two compared. */
export function runAddress(first: string, second?: string): string {
  const runs = second === undefined ? [first] : [first, second];
  return `/bots?${new URLSearchParams(runs.map((id) => ["run", id]))}`;
}
