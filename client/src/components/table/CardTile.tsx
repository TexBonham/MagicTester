import { memo, useEffect, type MouseEvent } from "react";
import { useTranslation } from "react-i18next";

import type { GameObject } from "../../adapter/types.ts";
import { useCounterDisplay } from "../../hooks/useCounterDisplay.ts";
import { useGameStore } from "../../stores/gameStore.ts";
import type { GroupedPermanent } from "../../viewmodel/battlefieldProps.ts";
import { emblemText } from "../../viewmodel/emblems.ts";
import { CardArt } from "./CardArt.tsx";
import { pictureOf, type CardPicture } from "./cardPicture.ts";
import { HowMany, PileCount } from "./PileCount.tsx";
import { samePropsAndPicture } from "./samePropsAndPicture.ts";
import { useTableMarks, type TileFlag } from "./tableMarks.ts";
import { EDGE, FOCUS_RING, nameType, tileColors, type TileColors } from "./tableTheme.ts";
import { numbersOf, tileStates } from "./tileState.ts";
import { useTileWords } from "./tileWords.ts";
import { useCardPointing } from "./useCardPointing.ts";
import { useLatest } from "./useLatest.ts";
import type { Asking } from "./useSplitPiles.ts";
import { useTableUse, type TileOffer } from "./useTableUse.ts";

interface CardTileProps {
  pile: GroupedPermanent;
  asking: Asking;
}

/** One pile of equal permanents, wherever permanents are shown: the player's rows and an opponent's open row. */
export const CardTile = memo(function CardTile({ pile, asking }: CardTileProps) {
  const card = useGameStore((s) => s.gameState?.objects[pile.ids[0]]);
  return card ? <Tile card={card} pile={pile} asking={asking} /> : null;
});

const OFFER_EDGE: Record<NonNullable<TileOffer>, TileFlag["edge"] | null> = { choose: "aimed", use: "usable", undo: null };

function Tile({ card, pile, asking }: CardTileProps & { card: GameObject }) {
  const { t } = useTranslation("game");
  const { nameOf, stateText } = useTileWords();
  const marks = useTableMarks();
  const counters = useCounterDisplay(card.id);
  const { offer, chosen, counts, press } = useTableUse(pile.ids);
  const pointing = useCardPointing(card.id);

  const name = nameOf(card);
  const count = pile.isUnboundedPile ? "∞" : pile.count;
  const states = tileStates(card, { standing: marks.standingOf(card), counters, fighting: marks.fights(card.id) }).map(stateText);
  const outOfReach = marks.outOfReach(card.id);
  if (outOfReach) states.unshift(outOfReach.text);
  const flags: TileFlag[] = [
    ...(chosen > 0 ? [{
      edge: "aimed" as const, text: pile.count === 1 ? t("solo.table.flag.chosen") : t("solo.table.flag.someChosen", { count: chosen }),
    }] : []),
    ...marks.flagsOf(card.id),
  ];
  const edge = flags.at(0)?.edge ?? (offer && OFFER_EDGE[offer]);
  const offerText = offer === "use" ? t("solo.table.use.usable")
    : offer === "undo" ? t("solo.table.use.untap")
    : offer === "choose" && chosen === 0 ? t("solo.table.canBeChosen") : null;
  const numbers = numbersOf(card, counters);
  // There is no room for it on the card: it stands in the button's name, and beside the preview.
  const ofEmblem = card.is_emblem ? emblemText(card) : null;

  const open = counts.length > 0 && asking.ids.has(card.id);
  const { close, toggle } = asking;
  useEffect(() => {
    if (asking.ids.has(card.id) && counts.length === 0) close();
  }, [asking.ids, card.id, close, counts.length]);

  return (
    <div
      {...pointing}
      data-object-id={card.id}
      data-grouped-ids={pile.count > 1 ? pile.ids.join(" ") : undefined}
      className="relative h-(--table-tile) w-(--table-tile-width) flex-none"
    >
      <TileFace
        name={name}
        label={[name, pile.count > 1 && `×${count}`, ...states, ofEmblem, numbers, ...flags.map(({ text }) => text), offerText].filter(Boolean).join(", ")}
        state={outOfReach?.short ?? states.at(0) ?? ""}
        numbers={numbers}
        flag={flags.at(0)?.text ?? null}
        shortFlag={flags.at(0)?.short ?? flags.at(0)?.text ?? null}
        edge={edge ? EDGE[edge] : null}
        piled={pile.count > 1}
        colors={tileColors(card)}
        picture={pictureOf(card, "table")}
        onPress={useLatest(press)}
      />
      {pile.count > 1 && (
        <PileCount count={count} name={name} asking={open} onAsk={counts.length > 0 ? () => toggle(pile.ids) : null} />
      )}
      {open && <HowMany name={name} counts={counts} onClose={close} />}
    </div>
  );
}

interface TileFaceProps {
  name: string;
  /** Everything that the card says, for those who don't see it. */
  label: string;
  state: string;
  numbers: string;
  flag: string | null;
  shortFlag: string | null;
  edge: string | null;
  piled: boolean;
  colors: TileColors;
  picture: CardPicture | null;
  onPress: (event: MouseEvent) => void;
}

/**
 * What is drawn of a card. It gets plain values, so that a change elsewhere on the table, which every card has to look
 * at, draws only the cards again that say something else than before.
 */
const TileFace = memo(function TileFace({ name, label, state, numbers, flag, shortFlag, edge, piled, colors, picture, onPress }: TileFaceProps) {
  const { paper, art, ink } = colors;
  return (
    <button
      type="button"
      onClick={onPress}
      aria-label={label}
      className={`flex size-full cursor-pointer flex-col rounded-md border-2 border-transparent text-left font-table-card ${FOCUS_RING}`}
      style={{
        background: paper,
        color: ink,
        borderColor: edge ?? undefined,
        boxShadow: piled ? `4px 4px 0 -1px var(--color-table-page), 5px 5px 0 0 ${art}` : undefined,
      }}
    >
      <span className={`min-h-(--table-tile-name) flex-none pl-[7px] pt-(--table-tile-top) font-semibold [overflow-wrap:anywhere] tile-bare:line-clamp-2 ${piled ? `pr-[30px] ${nameType(name, 22)}` : `pr-[7px] ${nameType(name, 34)}`}`}>
        {name}
      </span>
      <CardArt picture={picture} ground={art} className="mx-1.5 tile-bare:hidden" />
      <span className="relative flex h-(--table-tile-foot) flex-none items-center gap-1 whitespace-nowrap px-[7px] text-[13px]/none font-medium">
        {flag && (
          // On the picture; where that is too low, in the place of the state, and shorter.
          <span
            className="absolute bottom-[calc(100%+1px)] left-1.5 max-w-[calc(100%-12px)] truncate rounded px-[7px] py-px text-[13px]/[1.35] font-bold text-table-page tile-low:static tile-low:-ml-1 tile-low:min-w-0 tile-low:px-1"
            style={{ background: edge ?? undefined }}
          >
            <span className="tile-low:hidden">{flag}</span>
            <span className="hidden tile-low:inline">{shortFlag}</span>
          </span>
        )}
        <span className={`min-w-0 flex-1 truncate ${flag ? "tile-low:hidden" : ""}`}>{state}</span>
        <strong className="ml-auto flex-none text-base/none font-bold tabular-nums">{numbers}</strong>
      </span>
    </button>
  );
}, samePropsAndPicture);
