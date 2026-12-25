import type { GameLogEntry, LogSegment, PlayerId } from "../../adapter/types.ts";
import { filterLogByView, logPresentation } from "../../viewmodel/logFormatting.ts";

/** What happened in one turn, the latest first. */
export interface LogTurn {
  /** Of the entry that began the turn; also tells two turns apart. */
  seq: number;
  /** Whose turn it is; null before the first one. */
  owner: PlayerId | null;
  entries: GameLogEntry[];
}

const ownerOf = (segments: readonly LogSegment[]): PlayerId | null => {
  const name = segments.find((segment) => segment.type === "PlayerName");
  return name?.type === "PlayerName" ? name.value.player_id : null;
};

/** The log by turns, the latest turn first. Turns without an entry of their own are left out, and so are the steps. */
export function logTurns(log: GameLogEntry[]): LogTurn[] {
  const turns: LogTurn[] = [{ seq: -1, owner: null, entries: [] }];
  for (const entry of filterLogByView(log, "timeline")) {
    const { boundary } = logPresentation(entry);
    if (boundary === "Turn") turns.push({ seq: entry.seq, owner: ownerOf(entry.segments), entries: [] });
    else if (boundary === "None") turns.at(-1)!.entries.push(entry);
  }
  return turns
    .filter(({ entries }) => entries.length > 0)
    .map((turn) => ({ ...turn, entries: turn.entries.reverse() }))
    .reverse();
}

/** The latest `count` entries. */
export function latestEntries(turns: readonly LogTurn[], count: number): LogTurn[] {
  const kept: LogTurn[] = [];
  let left = count;
  for (const turn of turns) {
    if (left <= 0) break;
    kept.push({ ...turn, entries: turn.entries.slice(0, left) });
    left -= turn.entries.length;
  }
  return kept;
}

/** Who does it, where the sentence begins with a player, and the rest of it: "You", "draw a card". */
export function whoAndWhat(segments: readonly LogSegment[]): { who: PlayerId | null; what: readonly LogSegment[] } {
  const [first, second, ...rest] = segments;
  if (first?.type !== "PlayerName" || second?.type !== "Text" || !second.value.startsWith(" ")) return { who: null, what: segments };
  return { who: first.value.player_id, what: [{ ...second, value: second.value.trimStart() }, ...rest] };
}
