import { useNavigate, useParams, useSearchParams } from "react-router";

import { PASSIVE_DIFFICULTY } from "../constants/ai";
import { loopDetectionModeToQuery } from "../game/loopDetectionMode";
import { keepSoloDeck, keepSoloEvents, soloDeckOf, soloEventsOf, soloOpponentSeats } from "../services/soloPractice";
import { saveActiveGame, useGameStore } from "../stores/gameStore";

/** Starts the game on this route again, with the same setup, under a new game id. */
export function useRematch(mode: string | null): () => void {
  const navigate = useNavigate();
  const [searchParams] = useSearchParams();
  const { id: gameId } = useParams<{ id: string }>();

  return () => {
    const { gameState } = useGameStore.getState();
    const difficulty = searchParams.get("difficulty") ?? "Medium";
    const newId = crypto.randomUUID();
    // Preserve the original launch configuration (format, players,
    // first, source, draftId, …) by copying the current URL's searchParams.
    // Only drop params that are bound to this specific game instance — the
    // P2P join code and per-room name don't apply to a fresh game.
    const params = new URLSearchParams(searchParams);
    params.delete("code");
    params.delete("roomName");
    if (mode) params.set("mode", mode);
    params.set("difficulty", difficulty);
    // A resumed game's URL carries no `match` or `loop`; the engine's config is
    // what this game ran with.
    const matchConfig = gameState?.match_config;
    if (matchConfig) {
      params.set("match", matchConfig.match_type.toLowerCase());
      const loop = loopDetectionModeToQuery(matchConfig.loop_detection ?? { type: "Off" });
      if (loop) params.set("loop", loop);
      else params.delete("loop");
    }
    const formatConfig = gameState?.format_config;
    // A solo game hands over its do-nothing opponents, the deck it was dealt
    // and its events: without them the new game would seat the opponents
    // remembered for normal AI games, deal whichever deck is active now, and
    // have no events. It also takes over the resume pointer, so the home page
    // continues the new game.
    const soloSeats = difficulty === PASSIVE_DIFFICULTY
      ? soloOpponentSeats(Number(searchParams.get("players") ?? 2) - 1)
      : undefined;
    const launchDeck = soloSeats && gameId ? soloDeckOf(gameId) : undefined;
    const soloEvents = soloSeats && gameId ? soloEventsOf(gameId) : undefined;
    if (soloSeats) {
      saveActiveGame({ id: newId, mode: "ai", difficulty, aiSeats: soloSeats, formatConfig });
      if (launchDeck) keepSoloDeck(newId, launchDeck);
      if (soloEvents) keepSoloEvents(newId, soloEvents);
    }
    // `format` names the format but carries none of its edited knobs, and the
    // saved active-game record is keyed to the game id we are leaving — so a
    // custom starting life would revert to the format default here. Hand over
    // the config the engine actually played with, on the same router-state
    // channel `GameSetupPage` uses to start a game.
    navigate(`/game/${newId}?${params.toString()}`, {
      state: {
        formatConfig,
        freshAiGameId: mode === "ai" ? newId : undefined,
        ...(soloSeats && { aiSeats: soloSeats }),
        ...(launchDeck && { launchDeck }),
        ...(soloEvents && { soloEvents }),
      },
    });
  };
}
