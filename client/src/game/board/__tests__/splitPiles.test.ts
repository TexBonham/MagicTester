import { describe, expect, it } from "vitest";

import { gameObjectFactory } from "../../../test/factories/gameObjectFactory";
import { groupByName } from "../../../viewmodel/battlefieldProps";
import { splitPiles } from "../combatPiles";

const swarm = [1, 2, 3, 4].map((id) => gameObjectFactory.creature(1, 1).named("Scute Swarm").withId(id).build());
const [pile] = groupByName(swarm, undefined, undefined, undefined, false);

describe("splitPiles", () => {
  it("splits a pile into the cards that belong together, each part in the pile's order", () => {
    const parts = splitPiles([pile], (id) => (id % 2 === 0 ? "even" : "odd"));

    expect(parts.map(({ ids, count, representative }) => ({ ids, count, front: representative.id }))).toEqual([
      { ids: [1, 3], count: 2, front: 1 },
      { ids: [2, 4], count: 2, front: 2 },
    ]);
  });

  it("leaves a pile alone whose cards all belong together", () => {
    expect(splitPiles([pile], () => "same")[0]).toBe(pile);
  });
});
