// How large the table view draws its lines and cards, so that as much as possible is on screen at once. The numbers
// are the layout itself: TableView publishes them as CSS variables, and the parts take their heights from those.

/** Full: the approved sizes. Low: a little lower, for a browser window on a laptop. Plain: cards without pictures;
 *  what does not fit even then is scrolled. */
export type TableDensity = "full" | "low" | "plain";

export interface TableRoom {
  width: number;
  height: number;
}

/** Heights and distances in px. */
export interface TableSizes {
  density: TableDensity;
  /** Around the view. */
  page: number;
  /** An opponent's line, and the player's. */
  line: number;
  /** Between two opponents' lines. */
  lineGap: number;
  /** Between the parts of the view. */
  gap: number;
  hand: number;
  /** A card in a row. */
  tile: number;
  tileGap: number;
  /** Above and below the cards of a row. */
  rowPad: number;
  rowGap: number;
  /** What the whole view needs. More than the room means that the rows scroll. */
  needed: number;
}

export const TILE_WIDTH = 142;
export const TURN_BAR_HEIGHT = 40;
export const SIDE_WIDTH = 340;
/** Between the rows and the column beside them. */
export const SIDE_GAP = 10;
/** The name at the start of a row, the distance to its first card, and the room after its last. */
export const ROW_NAME_WIDTH = 104;
export const ROW_SIDE_GAP = 8;

const FULL_FROM_HEIGHT = 840;

const FULL = { page: 10, line: 44, lineGap: 4, gap: 8, hand: 150, tileGap: 10, rowPad: 7, rowGap: 6 };
const LOW = { page: 8, line: 40, lineGap: 4, gap: 6, hand: 112, tileGap: 8, rowPad: 5, rowGap: 4 };
/** Inside a card: above its name, the name's room, and the line with the state and the numbers. The picture has the rest. */
export const TILE_INSIDE: Record<TableDensity, { top: number; name: number; foot: number }> = {
  full: { top: 3, name: 34, foot: 25 },
  low: { top: 2, name: 32, foot: 22 },
  plain: { top: 0, name: 30, foot: 22 },
};

/** How much of a card's picture there is room for. A word such as "to Opponent 1" is written on a tall one. */
export type TilePicture = "tall" | "low" | "none";
const TALL_FROM = 20;

export function tilePicture({ density, tile }: Pick<TableSizes, "density" | "tile">): TilePicture {
  if (density === "plain") return "none";
  const { name, foot } = TILE_INSIDE[density];
  return tile - TILE_EDGES - name - foot >= TALL_FROM ? "tall" : "low";
}
const TILE_EDGES = 4;

/** The width of the rows at this width of the window. */
export function rowsWidth(windowWidth: number, page: number): number {
  return windowWidth - 2 * page - SIDE_GAP - SIDE_WIDTH;
}

const FULL_TILE = 88;
const LOW_TILE = { min: 72, max: 84 };
const PLAIN_TILE = 56;

type Frame = typeof FULL;

/** The lines that a row of piles takes at this width. An empty row still takes one. */
function linesOf(piles: number, { page, tileGap }: Frame, width: number): number {
  const room = rowsWidth(width, page) - ROW_NAME_WIDTH - 2 * ROW_SIDE_GAP;
  const perLine = Math.max(1, Math.floor((room + tileGap) / (TILE_WIDTH + tileGap)));
  return Math.max(1, Math.ceil(piles / perLine));
}

/**
 * The sizes for a view of `room`, whose rows hold `pilesPerRow` piles. An opponent's open row counts as one of them.
 */
export function tableSizes(room: TableRoom, pilesPerRow: readonly number[], opponents = 3): TableSizes {
  /** Everything but the cards themselves, and how many lines of cards there are. */
  const measure = (frame: Frame) => {
    const lines = pilesPerRow.map((piles) => linesOf(piles, frame, room.width));
    const cardLines = lines.reduce((sum, count) => sum + count, 0);
    const around = 2 * frame.page + 4 * frame.gap
      + opponents * frame.line + Math.max(0, opponents - 1) * frame.lineGap
      + TURN_BAR_HEIGHT + frame.line + frame.hand
      + pilesPerRow.length * 2 * frame.rowPad + Math.max(0, pilesPerRow.length - 1) * frame.rowGap
      + (cardLines - pilesPerRow.length) * frame.tileGap;
    return { cardLines, around };
  };

  const full = measure(FULL);
  const fullNeeds = full.around + full.cardLines * FULL_TILE;
  if (room.height >= FULL_FROM_HEIGHT && fullNeeds <= room.height) {
    return { ...FULL, density: "full", tile: FULL_TILE, needed: fullNeeds };
  }

  const low = measure(LOW);
  const share = Math.floor((room.height - low.around) / Math.max(1, low.cardLines));
  if (share >= LOW_TILE.min) {
    const tile = Math.min(LOW_TILE.max, share);
    return { ...LOW, density: "low", tile, needed: low.around + low.cardLines * tile };
  }
  return { ...LOW, density: "plain", tile: PLAIN_TILE, needed: low.around + low.cardLines * PLAIN_TILE };
}

export function tableDensity(room: TableRoom, pilesPerRow: readonly number[], opponents?: number): TableDensity {
  return tableSizes(room, pilesPerRow, opponents).density;
}
