import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

import type { ManaColor } from "../../../adapter/types";
import { gameObjectFactory } from "../../../test/factories/gameObjectFactory";
import { EDGE, PIP_GROUND, tileColors, UNPLAYABLE_OPACITY } from "../tableTheme";

const rgb = (hex: string) => [1, 3, 5].map((at) => Number.parseInt(hex.slice(at, at + 2), 16) / 255);
/** WCAG's relative luminance of a `#rrggbb` color. */
function luminance(hex: string): number {
  const [r, g, b] = rgb(hex).map((part) => (part <= 0.04045 ? part / 12.92 : ((part + 0.055) / 1.055) ** 2.4));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}
function contrast(a: string, b: string): number {
  const [light, dark] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (light + 0.05) / (dark + 0.05);
}

/** What a color looks like at `opacity` over a ground. */
function over(hex: string, ground: string, opacity: number): string {
  const [front, back] = [rgb(hex), rgb(ground)];
  return `#${front.map((part, at) => Math.round((part * opacity + back[at] * (1 - opacity)) * 255).toString(16).padStart(2, "0")).join("")}`;
}

const card = (...color: ManaColor[]) => gameObjectFactory.creature().build({ color });
const TILES = {
  white: card("White"),
  blue: card("Blue"),
  black: card("Black"),
  red: card("Red"),
  green: card("Green"),
  gold: card("Green", "White"),
  colorless: gameObjectFactory.artifact().build({ color: [] }),
  land: gameObjectFactory.land().build({ color: [] }),
  tapped: gameObjectFactory.creature().tapped().build({ color: ["Green"] }),
};

describe("tileColors", () => {
  it("has the mockup's colors", () => {
    expect(tileColors(TILES.green)).toEqual({ paper: "#24402d", art: "#3f7a52", ink: "#f4f6f8" });
    expect(tileColors(TILES.white)).toEqual({ paper: "#4a4638", art: "#a79c74", ink: "#f4f6f8" });
    expect(tileColors(TILES.colorless)).toEqual({ paper: "#343b44", art: "#5d6975", ink: "#f4f6f8" });
    expect(tileColors(TILES.land)).toEqual({ paper: "#35382a", art: "#66704a", ink: "#f4f6f8" });
    expect(tileColors(TILES.tapped)).toEqual({ paper: "#262d35", art: "#46505a", ink: "#c3ccd5" });
  });

  it("tells every kind of card from the others", () => {
    const papers = Object.values(TILES).map((object) => tileColors(object).paper);

    expect(new Set(papers).size).toBe(papers.length);
  });

  it("gives a land that has a color that color", () => {
    const dryadArbor = gameObjectFactory.land().build({ color: ["Green"] });

    expect(tileColors(dryadArbor)).toEqual(tileColors(TILES.green));
  });

  it.each(Object.entries(TILES))("%s: the text can be read", (_kind, object) => {
    const { paper, ink } = tileColors(object);

    expect(contrast(ink, paper)).toBeGreaterThanOrEqual(4.5);
  });
});

/** The `--color-table-*` tokens of index.css, by the name after that. */
const TOKENS = Object.fromEntries(
  [...readFileSync(`${process.cwd()}/src/index.css`, "utf8").matchAll(/--color-table-([a-z-]+): (#[0-9a-f]{6});/g)]
    .map(([, name, value]) => [name, value]),
);

describe("the view's own colors", () => {
  const INKS = ["ink", "soft", "step-ink", "quiet"];
  const GROUNDS = ["page", "panel", "row", "step", "aimed-ground", "attack-ground"];

  it.each(INKS)("%s can be read on every ground", (ink) => {
    for (const ground of GROUNDS) expect(contrast(TOKENS[ink], TOKENS[ground])).toBeGreaterThanOrEqual(4.5);
  });

  it("has the mockup's three edges, readable as text on every ground and as the ground of dark text", () => {
    expect(EDGE).toEqual({ usable: "#f2b33d", aimed: "#7cc7ff", attacking: "#ff9a6b" });
    for (const edge of Object.values(EDGE)) {
      for (const ground of GROUNDS) expect(contrast(edge, TOKENS[ground])).toBeGreaterThanOrEqual(4.5);
      expect(contrast(TOKENS.page, edge)).toBeGreaterThanOrEqual(4.5);
    }
  });

  it.each(Object.entries(TILES))("%s: a card of the hand that can't be played now is faded, and can still be read", (_kind, object) => {
    const { paper, ink } = tileColors(object);
    const faded = (hex: string) => over(hex, TOKENS.page, UNPLAYABLE_OPACITY);

    expect(contrast(faded(ink), faded(paper))).toBeGreaterThanOrEqual(4.5);
  });

  it.each(Object.entries(PIP_GROUND))("%s: the sign on a cost can be read, faded too", (_sign, ground) => {
    const faded = (hex: string) => over(hex, TOKENS.page, UNPLAYABLE_OPACITY);

    expect(contrast(TOKENS.page, ground)).toBeGreaterThanOrEqual(4.5);
    expect(contrast(faded(TOKENS.page), faded(ground))).toBeGreaterThanOrEqual(4.5);
  });
});
