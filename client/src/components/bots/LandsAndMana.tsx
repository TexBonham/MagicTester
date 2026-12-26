import { useState } from "react";
import { useTranslation } from "react-i18next";

import { useNumberFormats } from "../../hooks/useNumberFormats";
import type { TurnSummary } from "../../services/botRuns";
import { MoreButton, ResultSection, ResultTile } from "./ResultParts";

/** The turns that the two tiles are about, or else the last one there was. */
const LAND_TURN = 5;
const MANA_TURN = 10;

const COLUMNS = ["turn", "lands.games", "lands.noLandPlayed", "lands.noLandInHand", "lands.unused"] as const;

/** Whether the deck had its lands and used its mana: two turns at a glance, and all of them as a table. */
export function LandsAndMana({ turns }: { turns: readonly TurnSummary[] }) {
  const { t } = useTranslation("game");
  const { one, share, whole } = useNumberFormats();
  const [showsAll, setShowsAll] = useState(false);
  const played = turns.filter(({ games }) => games > 0);
  if (played.length === 0) return null;
  const landTurn = Math.min(LAND_TURN, played.length);
  const manaTurn = Math.min(MANA_TURN, played.length);
  const [land, mana] = [played[landTurn - 1], played[manaTurn - 1]];

  return (
    <ResultSection title={t("bots.results.lands.title")}>
      <div className="grid grid-cols-2 gap-3">
        <ResultTile label={t("bots.results.lands.noLandOn", { turn: landTurn })} value={share(land.no_land_played, land.games)}>
          {t("bots.results.lands.ofGames", { count: land.games })}
        </ResultTile>
        <ResultTile label={t("bots.results.lands.unusedOn", { turn: manaTurn })} value={one(mana.mana_unused)}>
          {t("bots.results.lands.onAverage", { count: mana.games })}
        </ResultTile>
      </div>
      <MoreButton expanded={showsAll} onClick={() => setShowsAll(!showsAll)}>
        {t(showsAll ? "bots.results.lands.hideTurns" : "bots.results.lands.showTurns")}
      </MoreButton>
      {showsAll && (
        <div className="overflow-x-auto">
          <table className="w-full text-left text-sm text-slate-200 tabular-nums">
            <thead className="text-xs text-slate-400">
              <tr>
                {COLUMNS.map((column) => (
                  <th key={column} scope="col" className="py-1 pr-4 align-bottom font-medium">{t(`bots.results.${column}`)}</th>
                ))}
              </tr>
            </thead>
            <tbody className="divide-y divide-white/8">
              {played.map((turn, index) => (
                <tr key={index}>
                  <th scope="row" className="py-1 pr-4 font-normal">{index + 1}</th>
                  <td className="py-1 pr-4">{whole(turn.games)}</td>
                  <td className="py-1 pr-4">{share(turn.no_land_played, turn.games)}</td>
                  <td className="py-1 pr-4">{share(turn.no_land_in_hand, turn.games)}</td>
                  <td className="py-1 pr-4">{one(turn.mana_unused)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </ResultSection>
  );
}
