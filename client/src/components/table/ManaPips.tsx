import { Fragment } from "react";

import type { ManaCost } from "../../adapter/types.ts";
import { manaCostToShards } from "../../viewmodel/costLabel.ts";
import { PIP_GROUND } from "./tableTheme.ts";

const isColor = (sign: string): sign is keyof typeof PIP_GROUND => sign in PIP_GROUND;

/** The colors that can pay for a symbol, side by side: "G/W" is half green and half white. */
function groundOf(shard: string): string {
  const grounds = shard.split("/").filter((part) => part !== "P").map((part) => PIP_GROUND[isColor(part) ? part : "C"]);
  return grounds.length === 1 ? grounds[0] : `linear-gradient(135deg, ${grounds[0]} 50%, ${grounds[1]} 50%)`;
}

/** A mana cost as signs: ["2", "G"]. A card that costs nothing now, but does by what is printed on it, costs "0". */
export function costSigns(cost: ManaCost, printed: ManaCost): string[] {
  const signs = manaCostToShards(cost);
  return signs.length === 0 && manaCostToShards(printed).length > 0 ? ["0"] : signs;
}

/** So many signs can each stand on a card of the hand, close together. */
const MOST_SIGNS = 7;
/** So many kinds of signs fit there with a number beside each. */
const MOST_COUNTED = 3;

/** The signs of a very long cost by kind, with how many there are of each: eight green are "G ×8". */
function signGroups(signs: readonly string[]): { sign: string; count: number }[] {
  const kinds = [...new Set(signs)];
  if (signs.length <= MOST_SIGNS || kinds.length > MOST_COUNTED) return signs.map((sign) => ({ sign, count: 1 }));
  return kinds.map((sign) => ({ sign, count: signs.filter((other) => other === sign).length }));
}

/** All of a cost on one line of a card in hand. Where round signs don't fit, they get as narrow as their
 *  letters, with corners that leave the letters on their ground. */
export function ManaPips({ signs }: { signs: readonly string[] }) {
  const groups = signGroups(signs);
  // Two letters take the room of one and a half signs.
  const roomy = signs.length + signs.filter((sign) => sign.includes("/")).length / 2 <= 5;
  return (
    <span aria-hidden className={`flex h-[18px] flex-none ${roomy ? "gap-[3px]" : "gap-px"}`}>
      {groups.map(({ sign, count }, index) => (
        <Fragment key={index}>
          <span
            className={`flex h-[18px] items-center justify-center text-[13px]/none font-bold text-table-page ${roomy ? "min-w-[18px] rounded-full px-0.5" : `rounded-[5px] ${sign.length > 1 ? "basis-6" : "basis-[18px]"}`}`}
            style={{ background: groundOf(sign) }}
          >
            {sign.replaceAll("/", "")}
          </span>
          {count > 1 && <span className="mr-1 flex-none text-[13px]/[18px] font-bold">×{count}</span>}
        </Fragment>
      ))}
    </span>
  );
}
