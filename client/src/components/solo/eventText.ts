import type { TFunction } from "i18next";

import type { ScheduledEventRequest } from "../../adapter/types";

/** When an event comes and with which card, in one line. */
export function eventText(t: TFunction<"game">, { after_turn: turn, card, aim, timing }: ScheduledEventRequest): string {
  if (timing !== "InResponse") return t("solo.eventList.event", { turn, card });
  if (turn === 0) {
    return aim === "Commander"
      ? t("solo.eventList.counterCommanderFromStart", { card })
      : t("solo.eventList.counterNextSpellFromStart", { card });
  }
  return aim === "Commander"
    ? t("solo.eventList.counterCommander", { turn, card })
    : t("solo.eventList.counterNextSpell", { turn, card });
}
