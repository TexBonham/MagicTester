import { useTranslation } from "react-i18next";

import type { GameObject, ObjectId } from "../../adapter/types.ts";
import { useCommanderPlay } from "../../game/board/useCommanderPlay.ts";
import { useHandPlay } from "../../game/board/useHandPlay.ts";
import { useDisplayStack, type DisplayStackEntry } from "../../game/decision/useDisplayStack.ts";
import { isUnbounded, pillsOf, useCounterDisplay } from "../../hooks/useCounterDisplay.ts";
import { usePerspectivePlayerId, usePlayerId } from "../../hooks/usePlayerId.ts";
import { useSpectatorMode } from "../../hooks/useSpectatorMode.ts";
import { useGameStore } from "../../stores/gameStore.ts";
import { buildPTSources, formatPTDelta } from "../../viewmodel/attribution.ts";
import { formatCounterType } from "../../viewmodel/cardProps.ts";
import { emblemText } from "../../viewmodel/emblems.ts";
import { compareKeywords, getKeywordDisplayText, getKeywordOriginText } from "../../viewmodel/keywordProps.ts";
import { getKeywordRows } from "../../viewmodel/keywordRows.ts";
import { useSeatNames, useTargetedName } from "./seatNames.ts";
import { useTableMarks } from "./tableMarks.ts";
import { tileStates } from "./tileState.ts";
import { useTileWords } from "./tileWords.ts";

/** What the game knows of a card beyond what is printed on it, a line each, for the place beside the preview. */
export function useCardFacts(card: GameObject | null): string[] {
  const { t } = useTranslation("game");
  const entry = useDisplayStack().find(({ id, kind }) => id === card?.id && kind.type === "Spell");
  const ofPermanent = usePermanentFacts(card);
  const ofStack = useStackFacts(entry);
  const ofHand = useHandFacts(card);
  if (!card) return [];
  if (entry) return ofStack;
  if (card.is_emblem) return [[t("zone.emblem"), emblemText(card)].filter(Boolean).join(": ")];
  return card.zone === "Battlefield" ? ofPermanent : ofHand;
}

const NO_CARD = -1 as ObjectId;

function usePermanentFacts(card: GameObject | null): string[] {
  const { t } = useTranslation("game");
  const { nameOf, stateText } = useTileWords();
  const marks = useTableMarks();
  const counters = useCounterDisplay(card?.id ?? NO_CARD);
  const objects = useGameStore((s) => s.gameState?.objects);
  const transientContinuousEffects = useGameStore((s) => s.gameState?.transient_continuous_effects);
  const derived = useGameStore((s) => s.gameState?.derived);
  const attribution = useGameStore((s) => (card ? s.gameState?.attribution?.[String(card.id)] : undefined));
  if (!card) return [];

  const deref = { objects, transientContinuousEffects };
  const keywords = [
    ...(getKeywordRows(derived, card.id) ?? []),
    ...(getKeywordRows(derived, card.id, "preview_only_keywords") ?? []),
  ].filter(({ origin }) => origin.kind !== "printed").sort((a, b) => compareKeywords(a.keyword, b.keyword));
  const { power, toughness, base_power, base_toughness } = card;
  const changed = base_power != null && base_toughness != null && (power !== base_power || toughness !== base_toughness);
  const outOfReach = marks.outOfReach(card.id);
  const carried = card.attachments.flatMap((id) => (objects?.[id] ? [nameOf(objects[id])] : []));
  return [
    ...(outOfReach ? [outOfReach.text] : []),
    // Counters and attached cards have lines of their own here, by kind and by name.
    ...tileStates(card, { standing: marks.standingOf(card), counters, fighting: marks.fights(card.id) })
      .filter(({ type }) => type !== "counters" && type !== "attached").map(stateText),
    ...marks.flagsOf(card.id).map(({ text }) => text),
    ...(changed ? [t("preview.basePT", { power: base_power, toughness: base_toughness })] : []),
    ...pillsOf(counters).map((row) => {
      const kind = formatCounterType(row.counter);
      return isUnbounded(row)
        ? t("solo.table.facts.counterKindEndless", { kind })
        : t("solo.table.facts.counterKind", { count: row.count, kind });
    }),
    ...(carried.length > 0 ? [t("solo.table.facts.carries", { names: carried.join(", ") })] : []),
    ...buildPTSources(attribution, card.id, deref)
      .map((bonus) => t("preview.ptDeltaFrom", { delta: formatPTDelta(bonus), source: bonus.sourceName })),
    ...keywords.map(({ keyword, origin }) => {
      const nameless = origin.kind === "unknown" || (origin.kind === "granted" && !origin.source_name);
      return nameless ? getKeywordDisplayText(keyword) : `${getKeywordDisplayText(keyword)} ${getKeywordOriginText(origin)}`;
    }),
  ];
}

/** Who put a line on the stack, and at what it is aimed: "Cast by Opponent 1", "aimed at Omnath". */
export function useStackFacts(entry: DisplayStackEntry | undefined): string[] {
  const { t } = useTranslation("game");
  const { nameOf } = useTileWords();
  const seatName = useSeatNames();
  const targetName = useTargetedName();
  const me = usePlayerId();
  const objects = useGameStore((s) => s.gameState?.objects);
  const targets = useGameStore((s) => (entry ? s.gameState?.derived?.stack_entry_details?.[String(entry.id)]?.targets : undefined));
  if (!entry) return [];

  const mine = entry.controller === me, name = seatName(entry.controller);
  const names = (targets ?? []).map(({ target, label }) => {
    if ("Player" in target) return targetName(target.Player);
    const object = objects?.[target.Object];
    return object ? nameOf(object) : label;
  });
  return [
    entry.kind.type === "Spell"
      ? mine ? t("solo.table.facts.castByYou") : t("solo.table.facts.castBy", { name })
      : mine ? t("solo.table.facts.yourAbility") : t("solo.table.facts.abilityOf", { name }),
    ...entry.paid,
    ...(names.length > 0 ? [t("solo.table.facts.aimedAt", { names: names.join(", ") })] : []),
    ...entry.modes,
    ...(entry.kind.type === "Ability" && entry.kind.description ? [entry.kind.description] : []),
  ];
}

function useHandFacts(card: GameObject | null): string[] {
  const { t } = useTranslation("game");
  const viewer = usePerspectivePlayerId();
  const hand = useHandPlay();
  const commander = useCommanderPlay(viewer);
  const watching = useSpectatorMode();
  // Who only watches a game plays nothing, now or later.
  if (!card || card.owner !== viewer || watching) return [];
  const isHeld = card.zone === "Hand", waits = card.zone === "Command" && card.is_commander === true;
  if (!isHeld && !waits) return [];
  return (waits ? commander : hand).playable(card.id) ? [] : [t("solo.table.facts.notNow")];
}
