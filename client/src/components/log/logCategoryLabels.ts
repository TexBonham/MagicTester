import type { ParseKeys } from "i18next";

import type { LogCategory } from "../../adapter/types.ts";

export const CATEGORY_LABEL_KEYS = {
  Game: "log.categoryGame",
  Turn: "log.categoryTurn",
  Stack: "log.categoryStack",
  Combat: "log.categoryCombat",
  Zone: "log.categoryZone",
  Life: "log.categoryLife",
  Mana: "log.categoryMana",
  State: "log.categoryState",
  Token: "log.categoryToken",
  Trigger: "log.categoryTrigger",
  Special: "log.categorySpecial",
  Destroy: "log.categoryDestroy",
  Debug: "log.categoryDebug",
} as const satisfies Record<LogCategory, ParseKeys<"game">>;
