import { memo, type MouseEvent } from "react";
import { useTranslation } from "react-i18next";

import type { GameObject } from "../../adapter/types.ts";
import { useSpectatorMode } from "../../hooks/useSpectatorMode.ts";
import { useGameStore } from "../../stores/gameStore.ts";
import { CardArt } from "./CardArt.tsx";
import { pictureOf, type CardPicture } from "./cardPicture.ts";
import type { HandSource } from "./heldCards.ts";
import { costSigns, ManaPips } from "./ManaPips.tsx";
import { EDGE, FOCUS_RING, nameType, tileColors, UNPLAYABLE_OPACITY, type TileColors } from "./tableTheme.ts";
import { samePropsAndPicture } from "./samePropsAndPicture.ts";
import { numbersOf } from "./tileState.ts";
import { useTileWords } from "./tileWords.ts";
import { useCardPointing } from "./useCardPointing.ts";
import { useLatest } from "./useLatest.ts";

const MARK = {
  command: "zone.commander", graveyard: "zone.graveyard", exile: "zone.exile", library: "zone.library",
} as const satisfies Record<Exclude<HandSource, "hand">, string>;

interface TableHandCardProps {
  card: GameObject;
  source: HandSource;
  playable: boolean;
  onPress: (card: GameObject, event: MouseEvent) => void;
}

/** A card that the player holds, or could play as if it were in the hand. */
export function TableHandCard({ card, source, playable, onPress }: TableHandCardProps) {
  const { t } = useTranslation("game");
  const { nameOf, typeOf } = useTileWords();
  const cost = useGameStore((s) => s.spellCosts[String(card.id)]) ?? card.mana_cost;
  // Who only watches a game has nothing to play, so no card is told apart.
  const waits = !useSpectatorMode() && !playable;
  const press = useLatest((event: MouseEvent) => onPress(card, event));

  const signs = costSigns(cost, card.mana_cost);
  const numbers = numbersOf(card);
  const mark = source === "hand" ? null : t(MARK[source]);
  const name = nameOf(card), type = typeOf(card);
  return (
    <div {...useCardPointing(card.id)} data-object-id={card.id} className="h-full w-[122px] flex-none">
      <Face
        name={name}
        label={[
          name, mark, type, numbers,
          signs.length > 0 && t("solo.table.cost", { cost: signs.join(" ") }),
          waits && t("solo.table.facts.notNow"),
        ].filter(Boolean).join(", ")}
        signs={signs.join(" ")}
        type={type}
        numbers={numbers}
        mark={mark}
        playable={playable}
        waits={waits}
        colors={tileColors(card)}
        picture={pictureOf(card, "table")}
        onPress={press}
      />
    </div>
  );
}

interface FaceProps {
  name: string;
  label: string;
  /** The mana cost, a space between two signs. */
  signs: string;
  type: string;
  numbers: string;
  mark: string | null;
  playable: boolean;
  /** It is in the player's hand, but can't be played now. */
  waits: boolean;
  colors: TileColors;
  picture: CardPicture | null;
  onPress: (event: MouseEvent) => void;
}

const Face = memo(function Face({ name, label, signs, type, numbers, mark, playable, waits, colors, picture, onPress }: FaceProps) {
  return (
    <button
      type="button"
      onClick={onPress}
      aria-label={label}
      className={`flex size-full cursor-pointer flex-col gap-[5px] rounded-lg border-2 border-transparent px-[7px] py-1.5 text-left font-table-card table-low:gap-[3px] ${FOCUS_RING}`}
      style={{
        background: colors.paper, color: colors.ink,
        borderColor: playable ? EDGE.usable : undefined, opacity: waits ? UNPLAYABLE_OPACITY : undefined,
      }}
    >
      <span className={`line-clamp-2 min-h-[30px] flex-none font-semibold [overflow-wrap:anywhere] ${nameType(name, 22)}`}>{name}</span>
      <ManaPips signs={signs === "" ? [] : signs.split(" ")} />
      <CardArt picture={picture} ground={colors.art} className="" />
      <span className="relative flex flex-none items-center justify-between gap-1 whitespace-nowrap text-[13px]/[1.35] font-medium">
        {mark && (
          <span className="absolute bottom-[calc(100%+7px)] left-1 rounded bg-table-soft px-[7px] py-px font-bold text-table-page table-low:static table-low:px-1">
            {mark}
          </span>
        )}
        <span className={`min-w-0 truncate ${mark ? "table-low:hidden" : ""}`}>{type}</span>
        <strong className="ml-auto flex-none text-[15px]/none font-bold tabular-nums">{numbers}</strong>
      </span>
    </button>
  );
}, samePropsAndPicture);
