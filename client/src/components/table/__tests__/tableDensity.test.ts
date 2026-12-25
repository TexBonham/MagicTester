import { describe, expect, it } from "vitest";

import { rowsMinimum, tableSizes, TURN_BAR_HEIGHT } from "../tableDensity";

/** Four rows, the first with this many piles. The others fit on one line. */
const rows = (piles: number) => [piles, 6, 6, 6];
const at = (height: number, width = 1536) => ({ width, height });

describe("the density", () => {
  const tableDensity = (...room: Parameters<typeof tableSizes>) => tableSizes(...room).density;

  it.each([
    // The mockup's height: everything at its size, then a second line of cards, then no pictures.
    [864, 6, "full"], [864, 12, "low"], [864, 24, "plain"],
    // A browser on the same laptop.
    [740, 6, "low"], [740, 12, "plain"], [740, 24, "plain"],
    // The lowest window that still gets the table.
    [640, 6, "plain"], [640, 12, "plain"], [640, 24, "plain"],
  ] as const)("at %i px high with %i piles in a row: %s", (height, piles, density) => {
    expect(tableDensity(at(height), rows(piles))).toBe(density);
  });

  it("goes low below 840 px, however much room one opponent leaves", () => {
    expect(tableDensity(at(840), rows(6), 1)).toBe("full");
    expect(tableDensity(at(839), rows(6), 1)).toBe("low");
  });

  it("counts the lines that the piles need at this width", () => {
    expect(tableDensity(at(864), [6, 6, 6, 6])).toBe("full");
    // Seven cards don't fit beside each other at 1536, and six don't at 1280.
    expect(tableDensity(at(864), [7, 6, 6, 6])).toBe("low");
    expect(tableDensity(at(864, 1280), [6, 1, 1, 1])).toBe("low");
  });

  it("counts the lines of a row by the widths of what stands in it", () => {
    const needed = (...row: number[]) => tableSizes(at(640), [...rows(6), row]).needed;
    const [CARD, LAND, ZONES] = [142, 100, 264];
    // 1058 px beside the row's name at 1536: a card, five lands and the zones with 8 px between two.
    const oneLine = needed(CARD);
    expect(needed(CARD, LAND, LAND, LAND, LAND, LAND, ZONES)).toBe(oneLine);
    expect(needed(CARD, CARD, LAND, LAND, LAND, LAND, LAND, ZONES)).toBeGreaterThan(oneLine);
    expect(needed()).toBe(oneLine);
  });

  it("counts an opponent's open row like the player's own", () => {
    expect(tableDensity(at(864), [...rows(6), 3])).toBe("low");
  });
});

describe("tableSizes", () => {
  const sizes = (height: number, piles: readonly number[], opponents = 3) =>
    tableSizes(at(height), piles, opponents);

  it("has the mockup's sizes at the mockup's height", () => {
    expect(sizes(864, rows(6))).toMatchObject({ density: "full", line: 44, hand: 150, tile: 88 });
  });

  it("fills a lower window without scrolling, and gives the cards what is left", () => {
    for (const height of [700, 720, 740, 760, 800, 839]) {
      const low = sizes(height, rows(6));
      expect(low.density).toBe("low");
      expect(low.needed).toBeLessThanOrEqual(height);
      expect(low.tile).toBeGreaterThanOrEqual(72);
      expect(low.tile).toBeLessThanOrEqual(88);
    }
    expect(sizes(740, rows(6)).tile).toBeGreaterThan(sizes(700, rows(6)).tile);
  });

  it("shows four rows of plain cards without scrolling in the lowest window", () => {
    expect(sizes(640, rows(6)).needed).toBeLessThanOrEqual(640);
  });

  it("keeps everything that is clicked at least 40 px high", () => {
    for (const height of [640, 740, 864]) {
      const { line, tile, hand } = sizes(height, rows(24));
      expect(Math.min(line, tile, hand)).toBeGreaterThanOrEqual(40);
    }
  });

  it("keeps two lines of the player's own cards in sight, and the opponents' lines too, whatever is open", () => {
    const wide = Array<number>(12).fill(142);
    for (const [width, height] of [[1180, 640], [1366, 650], [1366, 768], [1440, 760], [1536, 740]]) {
      const sizes = tableSizes({ width, height }, [...rows(24), wide, wide, wide]);
      const { page, gap, line, lineGap, hand, tile, rowPad, rowGap } = sizes;
      const own = rowsMinimum(sizes);
      expect(own).toBeGreaterThanOrEqual(2 * (tile + 2 * rowPad) + rowGap);
      const left = height - 2 * page - 4 * gap - TURN_BAR_HEIGHT - line - hand - own;
      // Three lines, and one open row.
      expect(left, `${width} x ${height}`).toBeGreaterThanOrEqual(3 * line + 3 * lineGap + tile + 2 * rowPad);
    }
  });
});
