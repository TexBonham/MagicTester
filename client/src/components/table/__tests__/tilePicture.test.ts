import { describe, expect, it } from "vitest";

import { tilePicture, tableSizes } from "../tableDensity";

describe("tilePicture", () => {
  it("is tall enough to write on at the approved size, and gone where cards are plain", () => {
    expect(tilePicture(tableSizes({ width: 1536, height: 864 }, [5, 5, 5, 6]))).toBe("tall");
    expect(tilePicture(tableSizes({ width: 1536, height: 740 }, [30, 5, 5, 6]))).toBe("none");
  });

  it("is too low to write on when the cards are lower than that", () => {
    expect(tilePicture({ density: "low", tile: 84 })).toBe("tall");
    expect(tilePicture({ density: "low", tile: 72 })).toBe("low");
  });
});
