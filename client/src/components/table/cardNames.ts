import { useCallback } from "react";
import { useTranslation } from "react-i18next";

import type { ObjectId } from "../../adapter/types.ts";
import { useGameStore } from "../../stores/gameStore.ts";
import { useTileWords } from "./tileWords.ts";

/** What the table calls these cards, each name once, in the given order. */
export function useCardNames(): (ids: readonly ObjectId[]) => string[] {
  const objects = useGameStore((s) => s.gameState?.objects);
  const { nameOf } = useTileWords();
  return useCallback(
    (ids) => [...new Set(ids.flatMap((id) => (objects?.[id] ? [nameOf(objects[id])] : [])))],
    [nameOf, objects],
  );
}

/** Several names as one phrase in the player's language: "A, B, and C", or with "or". */
export function useNameList(): (names: readonly string[], link?: "and" | "or") => string {
  const { i18n } = useTranslation();
  return useCallback(
    (names, link = "and") =>
      new Intl.ListFormat(i18n.language, { type: link === "and" ? "conjunction" : "disjunction" }).format(names),
    [i18n.language],
  );
}
