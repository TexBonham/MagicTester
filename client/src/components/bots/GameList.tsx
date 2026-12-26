import type { TFunction } from "i18next";
import { useEffect, useId, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link, useLocation, useNavigate } from "react-router";

import type { Ending, RunGame, RunHeader } from "../../services/botRuns";
import { menuButtonClass } from "../menu/buttonStyles";
import { Choice, MoreButton, ResultSection } from "./ResultParts";
import { WAYS_IN_LINE } from "./lossReasons";
import { FILTER_OF, GAME_FILTERS, type GameFilter, type GamePlace, type ReplayLinkState, type ResultsState } from "./gamePlace";
import { gameAddress } from "./runAddress";

/** So many games are drawn at first, and with each press more. A run can have thousands. */
const PART = 50;

function endingText(t: TFunction<"game">, ending: Ending, turnLimit: number): string {
  switch (ending.type) {
    case "Won": {
      const how = ending.card ?? ending.reasons.map((reason) => t(WAYS_IN_LINE[reason])).join(", ");
      return t("bots.results.games.wonOn", { turn: ending.turn, how });
    }
    case "LostToOwnCards":
      return ending.card === null
        ? t("bots.results.games.lostOn", { turn: ending.turn })
        : t("bots.results.games.lostTo", { turn: ending.turn, card: ending.card });
    case "TurnLimit":
      return t("bots.results.noWin", { turn: turnLimit });
    case "Stalled":
      return t("bots.results.games.stalled", { reason: ending.reason });
    case "Crashed":
      return t("bots.results.games.crashed", { reason: ending.message });
  }
}

interface GameListProps {
  run: RunHeader;
  games: readonly RunGame[];
  /** The build of the program that answers now: only the one that played a game can play it again. */
  build: string | null;
  /** The game that the player has just watched: the list opens there. */
  returnTo?: GamePlace | null;
  /** Told when it has done so, so that it isn't done again. */
  onReturned?: () => void;
}

/** The games of a run by their numbers, to watch one. */
export function GameList({ run, games, build, returnTo = null, onReturned }: GameListProps) {
  const { t } = useTranslation("game");
  const { pathname, search } = useLocation();
  const navigate = useNavigate();
  const reasonId = useId();
  const listRef = useRef<HTMLUListElement>(null);
  const [filter, setFilter] = useState<GameFilter>(returnTo?.filter ?? "all");
  const byFilter = useMemo(() => {
    const groups: Record<GameFilter, RunGame[]> = { all: [...games], won: [], noWin: [], ownCards: [], problems: [] };
    for (const game of games) groups[FILTER_OF[game.ending.type]].push(game);
    return groups;
  }, [games]);
  const listed = byFilter[filter];
  const [count, setCount] = useState(() => {
    const at = listed.findIndex(({ number }) => number === returnTo?.game);
    return PART * Math.max(1, Math.ceil((at + 1) / PART));
  });
  useEffect(() => {
    if (!returnTo) return;
    const row = listRef.current?.querySelector<HTMLElement>(`[data-game="${returnTo.game}"]`);
    row?.scrollIntoView({ block: "center" });
    row?.querySelector("a")?.focus({ preventScroll: true });
    onReturned?.();
  }, [onReturned, returnTo]);
  const otherBuild = build !== null && build !== run.build;
  const watch = (game: number) => {
    const place: GamePlace = { run: run.id, game, filter };
    return {
      to: gameAddress(run.id, game),
      state: { results: pathname + search, place } satisfies ReplayLinkState,
      // For the browser's own way back, which knows only what this address carried when it was left.
      onClick: () => void navigate(pathname + search, { replace: true, state: { place } satisfies ResultsState }),
    };
  };

  return (
    <ResultSection title={t("bots.results.games.title")}>
      <Choice
        label={t("bots.results.games.which")}
        options={GAME_FILTERS.map((value) => ({
          value,
          text: t(`bots.results.games.${value}`, { amount: byFilter[value].length }),
          disabled: byFilter[value].length === 0 && value !== filter,
        }))}
        chosen={filter}
        onChoose={(value) => {
          setFilter(value);
          setCount(PART);
        }}
      />
      {otherBuild && <p id={reasonId} className="text-xs leading-5 text-amber-200">{t("bots.results.games.otherBuild")}</p>}
      <ul ref={listRef} className="flex flex-col divide-y divide-white/8 text-sm text-slate-200">
        {listed.slice(0, count).map(({ number, ending }) => (
          <li key={number} data-game={number} className="flex min-h-11 items-center gap-3 py-1.5">
            <span className="flex min-w-0 flex-1 flex-col gap-x-3 sm:flex-row">
              <span className="w-24 shrink-0 text-slate-400 tabular-nums">{t("bots.results.games.game", { number })}</span>
              <span className="line-clamp-2 min-w-0 break-words">{endingText(t, ending, run.turn_limit)}</span>
            </span>
            {otherBuild ? (
              <button
                type="button"
                disabled
                aria-label={t("bots.results.games.watchGame", { number })}
                aria-describedby={reasonId}
                className={menuButtonClass({ tone: "neutral", size: "xs", disabled: true })}
              >
                {t("bots.results.games.watch")}
              </button>
            ) : (
              <Link
                {...watch(number)}
                aria-label={t("bots.results.games.watchGame", { number })}
                className={menuButtonClass({ tone: "neutral", size: "xs" })}
              >
                {t("bots.results.games.watch")}
              </Link>
            )}
          </li>
        ))}
      </ul>
      {listed.length > count && (
        <MoreButton onClick={() => setCount(count + PART)}>
          {t("bots.results.games.more", { count: Math.min(PART, listed.length - count) })}
        </MoreButton>
      )}
    </ResultSection>
  );
}
