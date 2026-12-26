import type { TFunction } from "i18next";
import { useTranslation } from "react-i18next";

import type { EventStatus, ScheduledEventView } from "../../adapter/types";
import { useGameStore } from "../../stores/gameStore";
import { ModalPanelShell } from "../ui/ModalPanelShell";
import { eventText } from "./eventText";

const STATUS_CLASS = {
  Waiting: "text-slate-400",
  Retrying: "text-amber-200",
  Played: "text-emerald-300",
} as const satisfies Record<EventStatus["type"], string>;

function statusText(t: TFunction<"game">, { status, timing }: ScheduledEventView): string {
  switch (status.type) {
    case "Waiting":
      return t("solo.eventList.waiting");
    case "Retrying":
      return t("solo.eventList.retrying");
    case "Played":
      return timing === "InResponse"
        ? t("solo.eventList.answered", { turn: status.turn })
        : t("solo.eventList.played", { turn: status.turn });
  }
}

/** The events of the game on screen and how far each has come, as the engine reports them. */
export function SoloEventsDialog({ open, onClose }: { open: boolean; onClose: () => void }) {
  const { t } = useTranslation("game");
  const scheduled = useGameStore((s) => s.gameState?.derived?.scheduled_events);
  if (!scheduled) return null;

  return (
    <ModalPanelShell
      open={open}
      eyebrow={t("solo.title")}
      title={t("solo.eventList.title")}
      // The turns of the list are the player's own, which the board's turn number is not.
      subtitle={scheduled.own_turn === 0
        ? t("solo.eventList.beforeFirstTurn")
        : t("solo.eventList.ownTurn", { turn: scheduled.own_turn })}
      onClose={onClose}
      maxWidthClassName="max-w-lg"
      bodyClassName="overflow-y-auto"
    >
      <ul className="flex flex-col divide-y divide-white/10 px-4 lg:px-6">
        {/* By position: the list never changes during a game, and two events can be the same. */}
        {scheduled.events.map((event, index) => (
          <li key={index} className="flex flex-col gap-1 py-3">
            <span className="text-sm text-white">{eventText(t, { ...event, card: event.card_name })}</span>
            <span className={`text-xs ${STATUS_CLASS[event.status.type]}`}>{statusText(t, event)}</span>
          </li>
        ))}
      </ul>
    </ModalPanelShell>
  );
}
