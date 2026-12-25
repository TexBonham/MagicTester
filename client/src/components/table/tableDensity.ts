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
/** A basic land of an opponent: its short name and its number. */
export const LAND_WIDTH = 100;
export const ZONE_WIDTH = 84;
export const ZONE_GAP = 6;
export const TURN_BAR_HEIGHT = 40;
export const SIDE_WIDTH = 340;
/** Between the rows and the column beside them. */
export const SIDE_GAP = 10;
/** The name at the start of a row, the distance to its first card, and the room after its last. */
export const ROW_NAME_WIDTH = 104;
export const ROW_SIDE_GAP = 8;
/** The line below a scrolled area that says what lies outside it (`ScrollHints`). */
export const HINT_LINE = 30;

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

/** What stands in a row: so many piles, or the width of each thing where not all of them are as wide as a card. */
export type RowContent = number | readonly number[];

/** The width of an open row's zone buttons, which stay on one line. */
export const zonesWidth = (zones: number) => zones * ZONE_WIDTH + (zones - 1) * ZONE_GAP;

/** The lines that a row takes at this width, filled as the browser fills them. An empty row still takes one. */
function linesOf(content: RowContent, { page, tileGap }: Frame, width: number): number {
  const room = rowsWidth(width, page) - ROW_NAME_WIDTH - 2 * ROW_SIDE_GAP;
  const widths = typeof content === "number" ? Array<number>(content).fill(TILE_WIDTH) : content;
  let lines = 1, used = 0;
  for (const thing of widths) {
    if (used > 0 && used + tileGap + thing > room) [lines, used] = [lines + 1, 0];
    used += used > 0 ? tileGap + thing : thing;
  }
  return lines;
}

/** So many lines of the player's own cards stay in sight, however much of the opponents' is open. */
const OWN_LINES_KEPT = 2;

/** The least height of the player's rows, with the line that says how to reach the others. */
export function rowsMinimum({ tile, rowPad, rowGap }: TableSizes): number {
  return OWN_LINES_KEPT * (tile + 2 * rowPad) + (OWN_LINES_KEPT - 1) * rowGap + HINT_LINE;
}

/** The sizes for a view of `room` with these rows. An opponent's open row counts as one of them. */
export function tableSizes(room: TableRoom, rows: readonly RowContent[], opponents = 3): TableSizes {
  /** Everything but the cards themselves, and how many lines of cards there are. */
  const measure = (frame: Frame) => {
    const lines = rows.map((content) => linesOf(content, frame, room.width));
    const cardLines = lines.reduce((sum, count) => sum + count, 0);
    const around = 2 * frame.page + 4 * frame.gap
      + opponents * frame.line + Math.max(0, opponents - 1) * frame.lineGap
      + TURN_BAR_HEIGHT + frame.line + frame.hand
      + rows.length * 2 * frame.rowPad + Math.max(0, rows.length - 1) * frame.rowGap
      + (cardLines - rows.length) * frame.tileGap;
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
