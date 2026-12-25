import type { GameObject, ManaColor } from "../../adapter/types.ts";

// The colors of cards in the table view, and the three edges that say what a card or a player has to do with the
// decision at hand. The view's own grounds and inks are Tailwind tokens: `--color-table-*` in index.css.

export interface TileColors {
  /** The card's ground. */
  paper: string;
  /** What stands where the picture is missing or still loading. */
  art: string;
  /** Text on the paper. */
  ink: string;
}

const INK = "#f4f6f8";

const TAPPED: TileColors = { paper: "#262d35", art: "#46505a", ink: "#c3ccd5" };
const GOLD: TileColors = { paper: "#4b3c18", art: "#a5853c", ink: INK };
const COLORLESS: TileColors = { paper: "#343b44", art: "#5d6975", ink: INK };
const LAND: TileColors = { paper: "#35382a", art: "#66704a", ink: INK };
const OF_COLOR: Record<ManaColor, TileColors> = {
  White: { paper: "#4a4638", art: "#a79c74", ink: INK },
  Blue: { paper: "#1f3b54", art: "#3f7099", ink: INK },
  Black: { paper: "#352c40", art: "#6a5c7c", ink: INK },
  Red: { paper: "#4d2a27", art: "#a0564a", ink: INK },
  Green: { paper: "#24402d", art: "#3f7a52", ink: INK },
};

/** A card's colors: gray while it is tapped, else by its color, and by its type where it has none. */
export function tileColors({ tapped, color, card_types }: GameObject): TileColors {
  if (tapped) return TAPPED;
  if (color.length > 1) return GOLD;
  if (color.length === 1) return OF_COLOR[color[0]];
  return card_types.core_types.includes("Land") ? LAND : COLORLESS;
}

/** The grounds of the signs of a mana cost; `C` for every other kind of mana, and for a number. */
export const PIP_GROUND = { W: "#efe6c2", U: "#8fc3ec", B: "#b9aecb", R: "#f0a08f", G: "#8fd0a0", C: "#cfd6dd" };

/** How much of a card in hand shows that can't be played now. */
export const UNPLAYABLE_OPACITY = 0.7;

/** Usable: the player can use it now. Aimed: a spell or a choice is about it. Attacking: it attacks or is attacked.
 *  An edge never stands alone: the same is said in a word on the card, or in the button's name. */
export const EDGE: Record<"usable" | "aimed" | "attacking", string> = {
  usable: "#f2b33d",
  aimed: "#7cc7ff",
  attacking: "#ff9a6b",
};

/** The ring of the button that has the keyboard's focus: inside the button, where no scrolled area cuts it off, and in
 *  the color of its text, which can be read on every ground. */
export const FOCUS_RING = "focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-current";

/** A button in the line of tools at the end of the decision box. */
export const TOOL_BUTTON =
  `flex h-8 flex-none cursor-pointer items-center justify-center rounded-md border border-table-outline px-2.5 text-[13px] font-medium text-table-ink hover:bg-white/5 ${FOCUS_RING}`;

/** How a control that both views have is drawn: as a chip among the classic board's others, or as such a tool. */
export type ToolLook = "chip" | "tool";

/** The size of a card's name: a little smaller where it has more than `fits` letters, so that it still takes two lines. */
export function nameType(name: string, fits: number): string {
  return name.length > fits ? "text-[13px]/[15px] tracking-tight" : "text-sm/[15px]";
}
