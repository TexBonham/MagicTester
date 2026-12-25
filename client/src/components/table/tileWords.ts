import { useMemo } from "react";
import { useTranslation } from "react-i18next";

import type { AttackTarget, GameObject, PlayerId } from "../../adapter/types.ts";
import { useCardNameLocalizer } from "../../hooks/useCardNameLocalizer.ts";
import { usePlayerId } from "../../hooks/usePlayerId.ts";
import { useGameStore } from "../../stores/gameStore.ts";
import { faceDownMarkerName } from "../card/faceDownMarker.ts";
import { liesFaceDown } from "./cardPicture.ts";
import { shortName } from "./playerFacts.ts";
import { useSeatNames } from "./seatNames.ts";
import type { TileState } from "./tileState.ts";

/** How the table view says things about cards. */
export interface TileWords {
  /** The card's name in the player's language: "Beast token", or what a card is called while it is face down. */
  nameOf(card: GameObject): string;
  /** The name without its title, for a place inside another card's text: "Omnath". */
  shortNameOf(card: GameObject | undefined): string;
  /** "to Opponent 1" and in short "to Opp. 1", "to you", "to Freyalise". */
  attackText(target: AttackTarget): { text: string; short?: string };
  /** "Opponent 1" or in short "Opp. 1", "Freyalise". */
  targetName(target: AttackTarget, length?: "full" | "short"): string;
  stateText(state: TileState): string;
  /** The kind of card in one word. Of an artifact creature that is the creature: the last one is the noun. */
  typeOf(card: GameObject): string;
}

const NAMED_TYPES = ["Artifact", "Battle", "Creature", "Enchantment", "Instant", "Land", "Planeswalker", "Sorcery"] as const;

export function useTileWords(): TileWords {
  const { t } = useTranslation("game");
  const localizedName = useCardNameLocalizer();
  const seatName = useSeatNames();
  const shortSeatName = useSeatNames("short");
  const me = usePlayerId();
  const objects = useGameStore((s) => s.gameState?.objects);

  return useMemo(() => {
    const nameOf = (card: GameObject): string => {
      if (liesFaceDown(card)) return faceDownMarkerName(true, card.face_down_cause) ?? t("card.faceDownName");
      if (card.is_emblem) {
        const { emblem_source: source } = card;
        return source ? t("solo.table.emblem", { name: localizedName(source.name) }) : t("zone.emblem");
      }
      const name = localizedName(card.name);
      return card.is_token ? t("solo.table.token", { name }) : name;
    };
    const shortNameOf = (card: GameObject | undefined) => (card ? shortName(liesFaceDown(card) ? nameOf(card) : localizedName(card.name)) : "");
    const targetName = (target: AttackTarget, length: "full" | "short" = "full") => {
      if (target.type !== "Player") return shortNameOf(objects?.[target.data]);
      return length === "full" ? seatName(target.data) : shortSeatName(target.data);
    };
    const attackText = (target: AttackTarget) => {
      if (target.type !== "Player") return { text: t("solo.table.flag.to", { name: targetName(target) }) };
      if (target.data === me) return { text: t("solo.table.flag.toYou") };
      return {
        text: t("solo.table.flag.to", { name: targetName(target) }),
        short: t("solo.table.flag.to", { name: targetName(target, "short") }),
      };
    };
    const onPlayer = (host: PlayerId) => (host === me ? t("solo.table.state.onYou") : t("solo.table.state.on", { name: seatName(host) }));

    const stateText = (state: TileState): string => {
      switch (state.type) {
        case "cant":
          return state.role === "Attack" ? t("solo.table.state.cantAttack") : t("solo.table.state.cantBlock");
        case "on":
          return state.host.type === "Player"
            ? onPlayer(state.host.data)
            : t("solo.table.state.on", { name: shortNameOf(objects?.[state.host.data]) });
        case "damage":
        case "attached":
          return t(`solo.table.state.${state.type}`, { count: state.count });
        case "counters":
          return state.count === "∞" ? t("solo.table.state.countersEndless") : t("solo.table.state.counters", { count: state.count });
        case "tapped":
        case "justArrived":
        case "phasedOut":
        case "loyalty":
        case "commander":
        case "ready":
          return t(`solo.table.state.${state.type}`);
      }
    };
    const typeOf = (card: GameObject): string => {
      const last = card.card_types.core_types.at(-1) ?? "";
      const named = NAMED_TYPES.find((type) => type === last);
      return named ? t(`solo.table.types.${named}`) : last;
    };
    return { nameOf, shortNameOf, attackText, targetName, stateText, typeOf };
  }, [localizedName, me, objects, seatName, shortSeatName, t]);
}
