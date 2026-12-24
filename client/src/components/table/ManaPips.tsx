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

export function ManaPips({ signs }: { signs: readonly string[] }) {
  return (
    <span aria-hidden className="flex h-[18px] flex-none gap-[3px] overflow-hidden">
      {signs.map((sign, index) => (
        <span
          key={index}
          className="flex h-[18px] min-w-[18px] items-center justify-center rounded-full px-0.5 text-[13px]/none font-bold text-table-page"
          style={{ background: groundOf(sign) }}
        >
          {sign.replaceAll("/", "")}
        </span>
      ))}
    </span>
  );
}
