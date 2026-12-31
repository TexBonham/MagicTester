import { useTranslation } from "react-i18next";

import type {
  ObjectId,
  PlayerId,
  StackDisplayGroup,
  StackEntry,
  StackEntryDisplay,
  StackPaidFactView,
  TargetRef,
} from "../../adapter/types.ts";
import { stackEntrySourceName } from "../../components/stack/stackEntryPicture.ts";
import { useCardNameLocalizer } from "../../hooks/useCardNameLocalizer.ts";
import { useCanActForWaitingState, usePlayerId } from "../../hooks/usePlayerId.ts";
import { useGameStore } from "../../stores/gameStore.ts";
import { useMultiplayerStore } from "../../stores/multiplayerStore.ts";
import { usePreferencesStore } from "../../stores/preferencesStore.ts";
import { stackEntryDescription } from "../../utils/stackEntryDescription.ts";
import { getWaitingForObjectChoiceIds } from "../../viewmodel/gameStateView.ts";
import { formatPaidFact, stackAbilityLabel, stackController, stackPiles, stackTargetLabels } from "./stackView.ts";

export type DisplayStackKind =
  | { type: "Spell" }
  /** An ability (or old-rules combat damage): its kind in words, and the ability's own text. */
  | { type: "Ability"; label: string; description: string | undefined };

/** One line of the stack: an entry, or a group of like entries that the engine folds into one. */
export interface DisplayStackEntry {
  /** The entry that is drawn, for `data-stack-entry`. */
  id: ObjectId;
  /** The card it comes from, for the preview. */
  sourceId: ObjectId;
  /** Every entry this line stands for: its length is the count to show. */
  memberIds: readonly ObjectId[];
  /** The card's name, in the player's language. */
  name: string;
  controller: PlayerId;
  kind: DisplayStackKind;
  /** What it is aimed at, as names. */
  targets: readonly string[];
  /** The same targets, one for one, for a view with names of its own for the players. */
  targetRefs: readonly TargetRef[];
  /** What was chosen and paid for a spell, as far as it matters to an answer (`TOLD`): "X=4", "kicked". */
  paid: readonly string[];
  /** The modes that were chosen for a spell, in the card's words. */
  modes: readonly string[];
  /** What to send as `ChooseTarget`'s object while this player may choose this line, else `null`. */
  choice: ObjectId | null;
}

/**
 * What a line says of the choices and payments for a spell. The mana and its colors would stand on nearly every
 * spell, and `CastVariant` can be a text of the engine's own.
 */
const TOLD: ReadonlySet<StackPaidFactView["type"]> = new Set(["XValue", "Kicked", "AdditionalCostPaid", "Convoked"] as const);

const EMPTY_STACK: StackEntry[] = [];
const EMPTY_GROUPS: StackDisplayGroup[] = [];
const EMPTY_DETAILS: Record<string, StackEntryDisplay> = {};

/**
 * The stack as a list, the entry that resolves next first. Grouping, names, controllers and targets
 * are those of the classic stack panel (`stackView.ts`).
 */
export function useDisplayStack(): DisplayStackEntry[] {
  const { t } = useTranslation("game");
  const playerId = usePlayerId();
  const canAct = useCanActForWaitingState();
  const stack = useGameStore((s) => s.gameState?.stack ?? EMPTY_STACK);
  const groups = useGameStore((s) => s.gameState?.derived?.stack_display_groups ?? EMPTY_GROUPS);
  const detailsByEntry = useGameStore((s) => s.gameState?.derived?.stack_entry_details ?? EMPTY_DETAILS);
  const objects = useGameStore((s) => s.gameState?.objects);
  const waitingFor = useGameStore((s) => s.waitingFor);
  const showOwnerPrintings = usePreferencesStore((s) => s.showOwnerPrintings);
  const localizedName = useCardNameLocalizer();
  // Subscribe for the players' names, which the targets carry.
  useMultiplayerStore((s) => s.playerNames);

  const choiceIds = new Set(getWaitingForObjectChoiceIds(waitingFor));
  const { piles } = stackPiles(stack, groups, detailsByEntry, choiceIds, showOwnerPrintings);
  return piles.map(({ entry, choiceObjectId = entry.id, groupedObjectIds }): DisplayStackEntry => {
    const details = detailsByEntry[String(entry.id)];
    const sourceName = stackEntrySourceName(entry, objects?.[entry.source_id], details);
    const name = localizedName(sourceName);
    return {
      id: entry.id,
      sourceId: entry.source_id,
      memberIds: groupedObjectIds ?? [entry.id],
      name,
      controller: stackController(entry, details),
      kind: entry.kind.type === "Spell" ? { type: "Spell" } : {
        type: "Ability",
        label: stackAbilityLabel(entry, details, name, t),
        description: stackEntryDescription(entry, details, sourceName),
      },
      targets: stackTargetLabels(details, playerId),
      targetRefs: details?.targets?.map(({ target }) => target) ?? [],
      paid: details?.paid?.filter(({ type }) => TOLD.has(type)).map((fact) => formatPaidFact(fact, t)) ?? [],
      modes: entry.kind.type === "Spell" ? details?.selected_mode_labels ?? [] : [],
      choice: canAct && choiceIds.has(choiceObjectId) ? choiceObjectId : null,
    };
  }).reverse();
}
