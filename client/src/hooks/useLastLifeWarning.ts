import { useCallback } from "react";
import { useTranslation } from "react-i18next";

import type { GameAction } from "../adapter/types.ts";
import { useGameStore } from "../stores/gameStore.ts";
import { takesTheLastLife } from "../viewmodel/lastLife.ts";

/** The warning to show beside an answer, or `undefined` where the engine gives no reason for one. */
export function useLastLifeWarning(): (answer: GameAction) => string | undefined {
  const { t } = useTranslation("game");
  const named = useGameStore((s) => s.gameState?.derived?.last_life_answers);
  return useCallback(
    (answer) => (takesTheLastLife(named, answer) ? t("lastLife.warning") : undefined),
    [named, t],
  );
}
