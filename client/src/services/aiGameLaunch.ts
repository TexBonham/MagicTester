import type { NavigateFunction } from "react-router";

import type { FormatConfig } from "../adapter/types";
import { saveActiveGame, useGameStore, type ActiveGameMeta } from "../stores/gameStore";
import type { LaunchDeckSnapshot } from "./deckSubmission";
import type { SoloEvent } from "./soloEvents";

export interface AiGameLaunch {
  formatConfig: FormatConfig;
  /** Resume-pointer fields, or `null` for a route that keeps no pointer (GameSetupPage's native-engine start). */
  resume: Pick<ActiveGameMeta, "difficulty" | "aiSeats" | "pile" | "first"> | null;
  /** The URL query after `mode=ai&`, already encoded by the caller. */
  query: string;
  launchDeck?: LaunchDeckSnapshot;
  /** The events of a solo practice game (`services/soloEvents`). */
  soloEvents?: readonly SoloEvent[];
}

/**
 * Start a fresh local AI game: mint its id, write its resume pointer when the route keeps one, and
 * navigate. Router state carries the seats too, because writing the pointer is best-effort.
 */
export function launchAiGame(
  navigate: NavigateFunction,
  { formatConfig, resume, query, launchDeck, soloEvents }: AiGameLaunch,
): void {
  const gameId = crypto.randomUUID();
  if (resume) saveActiveGame({ id: gameId, mode: "ai", formatConfig, ...resume });
  useGameStore.setState({ gameId });
  navigate(`/game/${gameId}?mode=ai&${query}`, {
    state: {
      formatConfig,
      freshAiGameId: gameId,
      ...(resume?.aiSeats && { aiSeats: resume.aiSeats }),
      ...(launchDeck && { launchDeck }),
      ...(soloEvents?.length && { soloEvents }),
    },
  });
}
