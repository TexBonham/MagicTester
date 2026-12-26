import { useTranslation } from "react-i18next";

import { useNumberFormats } from "../../hooks/useNumberFormats";
import type { RunResults, WayToWin } from "../../services/botRuns";
import { ResultSection } from "./ResultParts";
import { WAYS_IN_LINE, WAY_LABELS, endsGameItself } from "./lossReasons";
import { QUIET_BAR } from "./runLines";

/** So many cards are named under "Most damage". */
const NAMED_CARDS = 3;

/** What decided the games, most frequent first, and below in gray those that weren't won. */
export function HowItWon({ run: { header, summary }, color }: { run: RunResults; color: string }) {
  const { t } = useTranslation("game");
  const labelOf = ({ reason, card }: WayToWin) => {
    if (card === null) return t(WAY_LABELS[reason]);
    return endsGameItself(reason) ? card : t("bots.ways.byCard", { card, how: t(WAYS_IN_LINE[reason]) });
  };
  const notWon = [
    { label: t("bots.results.noWin", { turn: header.turn_limit }), games: summary.no_win },
    { label: t("bots.results.ownCards"), games: summary.lost_to_own_cards },
  ].filter(({ games }) => games > 0);
  const damage = summary.damage.slice(0, NAMED_CARDS).map(({ card }) => card).join(", ");

  return (
    <ResultSection title={t("bots.results.howItWon")}>
      <ul className="flex flex-col gap-2.5">
        {summary.ways.map((way) => (
          <Bar key={`${way.reason} ${way.card}`} label={labelOf(way)} games={way.games} of={header.counted} color={color} />
        ))}
        {notWon.map(({ label, games }) => (
          <Bar key={label} label={label} games={games} of={header.counted} color={QUIET_BAR} />
        ))}
      </ul>
      {damage && <p className="text-xs leading-5 text-slate-400">{t("bots.results.mostDamage", { cards: damage })}</p>}
    </ResultSection>
  );
}

function Bar({ label, games, of, color }: { label: string; games: number; of: number; color: string }) {
  const { whole } = useNumberFormats();
  return (
    <li className="grid grid-cols-[minmax(0,1fr)_auto] items-center gap-x-3 gap-y-1 text-sm text-slate-200 sm:grid-cols-[minmax(0,15rem)_minmax(0,1fr)_3.5rem]">
      <span className="min-w-0 break-words">{label}</span>
      <span aria-hidden="true" className="order-last col-span-2 h-2.5 sm:order-none sm:col-span-1">
        <span
          className="block h-full min-w-0.5 rounded-r-[4px]"
          style={{ width: `${(100 * games) / Math.max(of, 1)}%`, backgroundColor: color }}
        />
      </span>
      <span className="text-right font-semibold text-white tabular-nums">{whole(games)}</span>
    </li>
  );
}
