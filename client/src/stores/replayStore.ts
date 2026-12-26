import { create } from "zustand";

import type { GameLogEntry, GameState, ReplayHeader } from "../adapter/types";
import { ReplayAdapter } from "../adapter/replay-adapter";
import { useGameStore } from "./gameStore";
import { useUiStore } from "./uiStore";

interface ReplayStoreState {
  adapter: ReplayAdapter | null;
  header: ReplayHeader | null;
  /** Total recorded actions. Valid scrub positions are `0..=totalActions`. */
  totalActions: number;
  currentIndex: number;
  isPlaying: boolean;
  /** Actions advanced per second while playing. */
  playbackSpeed: number;
  isLoading: boolean;
  error: string | null;
  /** Whether the replay came with the game's log. A file that the player saved doesn't. */
  hasLog: boolean;
  /** The positions at which a turn of the game begins, as the log tells them; empty without one. */
  turnSteps: readonly number[];
}

interface ReplayStoreActions {
  /**
   * Parse and load a replay log (the JSON `replayExport.ts`/`exportReplayLog` produced). `log` is what each of its
   * actions wrote into the game's log, where somebody has kept that.
   */
  loadReplay: (replayJson: string, log?: readonly (readonly GameLogEntry[])[]) => Promise<void>;
  seek: (index: number) => Promise<void>;
  stepForward: () => Promise<void>;
  stepBackward: () => Promise<void>;
  /** To where the next turn of the game begins; nowhere in the last one. */
  nextTurn: () => Promise<void>;
  /** To where the turn at hand began, and from there to the one before it. */
  previousTurn: () => Promise<void>;
  play: () => void;
  pause: () => void;
  setSpeed: (actionsPerSecond: number) => void;
  /** Tear down the loaded replay and clear the shared game store. */
  unload: () => void;
}

export type ReplayStore = ReplayStoreState & ReplayStoreActions;

let playTimer: ReturnType<typeof setInterval> | null = null;
/** Bumped by `unload`; a `loadReplay` whose captured value is behind it is stale. */
let replayLoadAttempt = 0;

function stopPlayTimer(): void {
  if (playTimer !== null) {
    clearInterval(playTimer);
    playTimer = null;
  }
}

/** The log of the loaded replay as one list, and how much of it belongs to each position. */
interface ReplayLogLines {
  entries: readonly GameLogEntry[];
  /** `ends[k]`: so many entries were written before position `k`. */
  ends: readonly number[];
}
const NO_LOG: ReplayLogLines = { entries: [], ends: [0] };
let loadedLog = NO_LOG;

/** Each action counts its own entries, but the log shows them as one list, so they are numbered through. */
function joinLog(log: readonly (readonly GameLogEntry[])[]): ReplayLogLines {
  const ends = [0];
  for (const written of log) ends.push(ends.at(-1)! + written.length);
  return { entries: log.flat().map((entry, seq) => ({ ...entry, seq })), ends };
}

function logUntil(index: number): GameLogEntry[] {
  const { entries, ends } = loadedLog;
  return entries.slice(0, ends[Math.min(index, ends.length - 1)]);
}

/** The positions after which the log has reached a turn that it hadn't before. */
function turnStepsOf(log: readonly (readonly GameLogEntry[])[]): number[] {
  let reached = 0;
  return log.flatMap((written, action) => {
    const turn = Math.max(0, ...written.map((entry) => entry.turn));
    if (turn <= reached) return [];
    reached = turn;
    return [action + 1];
  });
}

/**
 * Mirror the reconstructed state into the shared `gameStore` so the existing
 * board UI (`GameBoard` and friends, which read from `useGameStore` directly
 * rather than via props) renders it. `gameMode: "spectate"` — set once in
 * `loadReplay` — already disables all action dispatch (see
 * `game/dispatch.ts`, `hooks/usePlayerId.ts`), so this is read-only from the
 * board's perspective without needing any GamePage/GameProvider changes.
 */
function pushStateToGameStore(state: GameState | null, index: number): void {
  useGameStore.setState({
    gameState: state,
    waitingFor: state?.waiting_for ?? null,
    logHistory: logUntil(index),
  });
}

const initialState: ReplayStoreState = {
  adapter: null,
  header: null,
  totalActions: 0,
  currentIndex: 0,
  isPlaying: false,
  playbackSpeed: 2,
  isLoading: false,
  error: null,
  hasLog: false,
  turnSteps: [],
};

export const useReplayStore = create<ReplayStore>()((set, get) => ({
  ...initialState,

  loadReplay: async (replayJson, log) => {
    get().unload();
    const attempt = replayLoadAttempt;
    const throwIfStale = () => {
      if (attempt !== replayLoadAttempt) throw new Error("Replay load superseded");
    };
    set({ isLoading: true, error: null });

    const adapter = new ReplayAdapter();
    try {
      await adapter.initialize();
      throwIfStale();
      const totalActions = await adapter.loadReplay(replayJson);
      throwIfStale();
      const header = await adapter.header();
      throwIfStale();
      const state = await adapter.seek(0);
      throwIfStale();

      useGameStore.setState({
        gameId: "replay",
        gameMode: "spectate",
        adapter,
        legalActions: [],
        endContinuousEffectOffers: [],
        legalActionsByObject: {},
        activationBlockReasons: {},
        autoPassRecommended: false,
        spellCosts: {},
        stateHistory: [],
        turnCheckpoints: [],
      });
      loadedLog = log ? joinLog(log) : NO_LOG;
      pushStateToGameStore(state, 0);

      set({
        adapter, header, totalActions, currentIndex: 0, isLoading: false,
        hasLog: log !== undefined, turnSteps: log ? turnStepsOf(log) : [],
      });
    } catch (err) {
      adapter.dispose();
      if (attempt !== replayLoadAttempt) return;
      set({ isLoading: false, error: err instanceof Error ? err.message : String(err) });
      throw err;
    }
  },

  seek: async (index) => {
    const { adapter, totalActions } = get();
    if (!adapter) return;
    const clamped = Math.max(0, Math.min(index, totalActions));
    try {
      const state = await adapter.seek(clamped);
      set({ currentIndex: clamped, error: null });
      pushStateToGameStore(state, clamped);
    } catch (err) {
      // A reconstruction desync (ReplayError::Desync — see
      // crates/engine/src/game/replay.rs) is a real failure, not "nothing to
      // show": surface it instead of silently leaving the board on the last
      // good frame. Caught here (rather than left to propagate) because
      // `seek` is driven from fire-and-forget call sites (the scrubber
      // input, the play-loop interval) that can't otherwise react to a
      // rejected promise without producing an unhandled rejection.
      get().pause();
      set({ error: err instanceof Error ? err.message : String(err) });
    }
  },

  stepForward: async () => {
    await get().seek(get().currentIndex + 1);
  },

  stepBackward: async () => {
    await get().seek(get().currentIndex - 1);
  },

  nextTurn: async () => {
    const { currentIndex, turnSteps, seek } = get();
    const next = turnSteps.find((step) => step > currentIndex);
    if (next !== undefined) await seek(next);
  },

  previousTurn: async () => {
    const { currentIndex, turnSteps, seek } = get();
    await seek(turnSteps.findLast((step) => step < currentIndex) ?? 0);
  },

  play: () => {
    stopPlayTimer();
    set({ isPlaying: true });
    playTimer = setInterval(() => {
      const { currentIndex, totalActions } = get();
      if (currentIndex >= totalActions) {
        get().pause();
        return;
      }
      void get().seek(currentIndex + 1);
    }, 1000 / Math.max(get().playbackSpeed, 0.1));
  },

  pause: () => {
    stopPlayTimer();
    set({ isPlaying: false });
  },

  setSpeed: (actionsPerSecond) => {
    set({ playbackSpeed: actionsPerSecond });
    if (get().isPlaying) {
      get().play();
    }
  },

  unload: () => {
    replayLoadAttempt += 1;
    stopPlayTimer();
    get().adapter?.dispose();
    loadedLog = NO_LOG;
    set({ ...initialState });
    // Leaving playback leaves no viewer open for the next session.
    useUiStore.getState().setSchemesDialogOpen(false);
    useGameStore.setState({
      gameId: null,
      gameMode: null,
      gameState: null,
      adapter: null,
      waitingFor: null,
      logHistory: [],
    });
  },
}));
