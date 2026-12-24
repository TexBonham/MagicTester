import { useCallback } from "react";
import { useTranslation } from "react-i18next";

import type { ObjectId } from "../../adapter/types.ts";
import { useCardNameLocalizer } from "../../hooks/useCardNameLocalizer.ts";
import { useGameStore } from "../../stores/gameStore.ts";
import { publicName } from "../../viewmodel/cardProps.ts";

/** The names of cards in the player's language, each once, in the given order. */
export function useCardNames(): (ids: readonly ObjectId[]) => string[] {
  const objects = useGameStore((s) => s.gameState?.objects);
  const localized = useCardNameLocalizer();
  return useCallback(
    (ids) => [...new Set(ids.flatMap((id) => {
      const object = objects?.[id];
      return object ? [localized(publicName(object))] : [];
    }))],
    [localized, objects],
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
