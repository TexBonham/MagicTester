import type { TFunction } from "i18next";
import { useEffect } from "react";
import { useTranslation } from "react-i18next";

import {
  HIDDEN_CARD_NAME,
  type CopyRetargetKeepLabel,
  type GameEvent,
  type GameObject,
  type PlayerId,
  type PublicZoneChoice,
  type TargetChoiceKind,
  type TargetObjectCategory,
  type WaitingFor,
} from "../../adapter/types.ts";
import { useGameDispatch } from "../../hooks/useGameDispatch.ts";
import { useCanActForWaitingState, usePlayerId } from "../../hooks/usePlayerId.ts";
import { useGameStore } from "../../stores/gameStore.ts";
import { getPlayerDisplayName } from "../../stores/multiplayerStore.ts";
import { useUiStore } from "../../stores/uiStore.ts";
import { renderDescription } from "../../utils/description.ts";
import { formatCounterType } from "../../viewmodel/cardProps.ts";
import {
  boardChoiceSelectedPower,
  buildBoardChoiceAction,
  canConfirmBoardChoice,
  getBoardChoiceView,
  getWaitingForPlayerChoiceIds,
  isBoardChoiceImmediate,
  type BoardChoiceIntent,
  type BoardChoiceView,
} from "../../viewmodel/gameStateView.ts";
import { type DecisionButton, decisionButton } from "./decisionButton.ts";
import { useSoleOwner } from "./soleOwner.ts";

/** Board-choice intents whose Cancel gates on the engine `legalActions` offer (Cancel-01). Constant set, hoisted to module scope so renders do not rebuild it. */
const IN_SCOPE_CANCEL_INTENTS = new Set(["crew", "saddle", "station"]);

/**
 * The two frames the prompt renders in, selected by whether the slot is a
 * single optional pick. A frame is NOT a wrapper around a noun: each phrase is
 * authored whole, per locale, per frame, because the "up to one" marker
 * REPLACES the article in en, replaces it AND re-inflects the noun in pl, and
 * precedes a RETAINED article in de/es/fr/it/pt. There is no prefix rule.
 */
type TargetFrame = "one" | "upToOne";

/**
 * The seven noun slugs a targeting phrase key may end in. Defined as a literal
 * union so a typo in ANY row of the map is a compile error at the map literal.
 * It cannot be caught at the `t()` call: `t()` accepts a plain `string` here
 * (see PermanentCard.tsx's shipped `Record<AbilityBlockKind, string>` ->
 * `t(MAP[k])`), so a mistyped key would otherwise render a raw i18n key.
 *
 * Six of the seven come from the map below. `player` is the exception, because
 * `TargetChoiceKind::Players` carries no category to key on — `targetPhrase`
 * names it directly, and it is one of the rows the catalog gate hand-writes.
 */
type TargetNounSlug =
  | "player"
  | "spell"
  | "creature"
  | "planeswalker"
  | "nonlandPermanent"
  | "targetPermanent"
  | "target";

/**
 * The two key unions `targetPhrase` builds — 14 noun phrases plus the 2
 * conjunctions below, which is the whole 16-key catalog product. Typing each
 * key as a template literal rather than a bare `string` is what makes drift in
 * EITHER half — frame or slug — a compile error at the construction site,
 * since `t()` would accept any `string` and render it raw.
 *
 * `orPlayer` gets its OWN union rather than a row in `TargetNounSlug`, because
 * it is a conjunction template carrying a `{{noun}}` placeholder, not a noun.
 * Folding it in would make `phrase("orPlayer")` type-check as though it named
 * one, and that call passes no `noun`, so the placeholder would render raw.
 */
type TargetPhraseKey = `targeting.${TargetFrame}.${TargetNounSlug}`;
type TargetOrPlayerKey = `targeting.${TargetFrame}.orPlayer`;

/**
 * CR 109.1: every engine object category gets a noun. TOTAL over the mirror
 * union — a `Record`, so widening the union without adding a slug here is a
 * type error at `pnpm run type-check`, not a runtime fallback.
 *
 * That totality stops at the language boundary, and this comment used to claim
 * otherwise. The union above is hand-written: `derived_views.rs` carries no
 * `ts_rs` binding (the crate does have one, on `types/interaction.rs` —
 * `DerivedViews` deliberately does not use it), so adding a
 * `TargetObjectCategory` variant engine-side compiles, leaves the union
 * untouched, keeps this `Record` total, and ships green while the engine emits
 * a category no key covers. Widening the enum means widening the union in the
 * same change; nothing mechanical will remind you.
 *
 * The VALUE type is `TargetNounSlug`, not `string`: `t()` accepts a plain
 * `string` in this repo, so a mistyped slug would otherwise ship green and
 * render a raw i18n key to the user. The union catches it at THIS literal.
 *
 * `Object` maps to the generic `target` slug ON PURPOSE: it is the offer the
 * engine declined to classify further, so the phrase must not name a card type.
 * The article hazard this note used to carry is GONE — the article is no longer
 * hard-coded in a frame template, it is part of each authored phrase — so a
 * vowel-initial noun is now the translator's problem, not a silent en defect.
 *
 * What a new category still costs: 14 authored strings, two per locale, and one
 * grammatical hazard no type can catch. Polish `upToOne.*` opens with "do
 * jednego", whose form agrees with the noun's gender, and all seven current
 * Polish nouns are masculine. A FEMININE category needs "do jednej", and
 * nothing here or in the locale gates compares values, so it would ship green.
 *
 * EXPORTED for the catalog gate in TargetingOverlay.test.tsx. The union above
 * is hand-written and so is checked against itself; only a test that iterates
 * THIS object can catch a typo duplicated into both. Exporting is what makes
 * the list under test the list that ships.
 */
export const TARGET_NOUN_SLUG: Record<TargetObjectCategory, TargetNounSlug> = {
  Spell: "spell",
  Creature: "creature",
  Planeswalker: "planeswalker",
  NonlandPermanent: "nonlandPermanent",
  Permanent: "targetPermanent",
  Object: "target",
};

const COPY_RETARGET_KEEP_LABEL_KEY = {
  Remaining: "targeting.keepRemainingCopyTargets",
  CurrentAndContinue: "targeting.keepCurrentTargetAndContinue",
  Current: "targeting.keepCurrentTarget",
} as const satisfies Record<CopyRetargetKeepLabel, string>;

/** What qualifies the instruction without being it, in the order of importance. */
export interface TargetingCaption {
  /** Which target of several; the card that asks; a trigger's damage; that an opponent announces it; the chosen mode; the ability's text. */
  kind: "slot" | "source" | "damage" | "chooser" | "mode" | "description";
  /** `mode` and `description` may hold mana symbols, for `RichLabel`. */
  text: string;
}

export interface TargetingPrompt {
  /** The instruction. It may hold mana symbols, for `RichLabel`. Of a target it says only what is to be chosen: "a creature". */
  text: string;
  /** The same as a whole sentence: "Choose a creature". */
  sentence: string;
  /** What the effect does, where the instruction can't say it. */
  effect: string | null;
  /** Which spell or permanent a payment protects. */
  protects: string | null;
  caption: TargetingCaption[];
  /** What other players have chosen for the same effect. */
  priorChoices: PublicZoneChoice[];
  /** Every player who is a legal target. */
  players: (DecisionButton & { player: PlayerId })[];
  cancel: DecisionButton | null;
  /** Sends the cards picked on the board; one card alone is sent by its click. */
  confirm: (DecisionButton & { intent: BoardChoiceIntent }) | null;
  skip: DecisionButton | null;
  /** A copy keeps this target, or all that are left. */
  keep: (DecisionButton & { keeps: "one" | "all" })[];
}

/** The question whose picks `selectedCardIds` holds; `undefined` while no view asks. */
let picksFor: WaitingFor | null | undefined;

/**
 * What the player is to choose on the board, with the buttons that go with it; `null` while nothing
 * is. The view only draws it: the cards themselves are clicked on the board.
 *
 * MOUNT IT ONCE: it empties the picked cards for every new question. A view may take another's place
 * in one commit: the picks stay. (Not under React's StrictMode, see `useSoleOwner`.)
 */
export function useTargetingPrompt(): TargetingPrompt | null {
  const { t } = useTranslation(["game", "common"]);
  const takenOver = useSoleOwner("useTargetingPrompt");
  const canActForWaitingState = useCanActForWaitingState();
  const localPlayerId = usePlayerId();
  const waitingFor = useGameStore((s) => s.waitingFor);
  const dispatch = useGameDispatch();
  const objects = useGameStore((s) => s.gameState?.objects);
  const stack = useGameStore((s) => s.gameState?.stack);
  const targetKind = useGameStore((s) => s.gameState?.derived?.current_target_kind);
  const copyRetargetKeepControls = useGameStore((s) => s.gameState?.derived?.copy_retarget_keep_controls);
  const legalActions = useGameStore((s) => s.legalActions);
  const allowsCancelCast = useGameStore((s) => s.gameState?.allows_cancel_cast);
  const selectedCardIds = useUiStore((s) => s.selectedCardIds);
  const clearSelectedCards = useUiStore((s) => s.clearSelectedCards);

  const isTargetSelection = waitingFor?.type === "TargetSelection" || waitingFor?.type === "TriggerTargetSelection";
  const isCopyTargetChoice = waitingFor?.type === "CopyTargetChoice";
  const isCopyRetarget = waitingFor?.type === "CopyRetarget";
  const isExploreChoice = waitingFor?.type === "ExploreChoice";
  const isEquipTarget = waitingFor?.type === "EquipTarget";
  // CR 701.36a: Populate — choose a creature token you control to copy.
  const isPopulateChoice = waitingFor?.type === "PopulateChoice";
  // CR 303.4 + CR 303.4g + CR 115.1: Return-as-Aura attach pick. Picker is a
  // CHOICE (not a target), but the action shape mirrors ExploreChoice
  // (`GameAction::ChooseTarget` with the chosen ObjectId).
  const isReturnAsAuraTarget = waitingFor?.type === "ReturnAsAuraTarget";
  // Digital-only Alchemy (no CR entry): a batch boon's "one of them" token-host
  // pick. Picker is a CHOICE (not a target), and the action shape mirrors
  // ReturnAsAuraTarget (`GameAction::ChooseTarget` with the chosen host ref).
  const isChooseTokenHost = waitingFor?.type === "ChooseTokenHost";
  // CR 509.4: choose which attacker a token put onto the battlefield blocking
  // blocks. Picker is a CHOICE (not a target), answered by `ChooseTarget` with
  // the chosen attacker's ObjectId — same board-pick shape as ChooseTokenHost.
  const isEntryBlockingAttackerChoice = waitingFor?.type === "EntryBlockingAttackerChoice";
  // CR 115.7: Single-target retargets (Bolt Bend, Misdirection) are picked on the
  // board through this prompt; multi-target retargets keep the dialog.
  const isRetargetChoice = waitingFor?.type === "RetargetChoice" && waitingFor.data.scope.type === "Single";
  // CR 608.2d + CR 115.10a: a single-pick resolution choice picked on the board. It is a
  // CHOICE made while the ability resolves, not a target — so no target wording, and no
  // Cancel: the spell or ability is already resolving (CR 608.2d), so nothing is left to
  // reverse; `CancelCast` backs out of an incomplete cast or activation (CR 734.1).
  // Highlights come from the engine's `eligible` via the shared click authorities.
  const isChooseObjectsSinglePick = waitingFor?.type === "ChooseObjectsSelection" && waitingFor.data.max === 1;
  // Skip (choose nothing) only when the engine-published `min` admits an empty selection.
  const canSkipObjectChoice = isChooseObjectsSinglePick && waitingFor.data.min === 0;
  // CR 115.7: Name the spell/ability being retargeted (the entry the redirect
  // resolved onto), so the player knows what they are choosing a new target for.
  const retargetSpellName = isRetargetChoice
    ? objects?.[stack?.[waitingFor.data.stack_entry_index]?.source_id ?? -1]?.name
    : undefined;
  const isTapCreatureChoice =
    waitingFor?.type === "PayCost" && waitingFor.data.kind.type === "TapCreatures";
  const boardChoice = getBoardChoiceView(waitingFor, objects, allowsCancelCast);
  const isBoardChoice = boardChoice != null;
  // Cancel-01 scope: only the five in-scope flows gate cancel on engine
  // legalActions. Every other cancel button keeps status-quo rendering:
  // for out-of-scope views `canCancel` is unconditionally true.
  const cancelGatedOnLegalActions =
    waitingFor?.type === "TargetSelection" ||
    waitingFor?.type === "EquipTarget" ||
    (boardChoice != null && IN_SCOPE_CANCEL_INTENTS.has(boardChoice.intent));
  const canCancel =
    !cancelGatedOnLegalActions ||
    legalActions.some((a) => a.type === "CancelCast");
  const selectedBoardChoiceIds = boardChoice
    ? selectedCardIds.filter((id) => boardChoice.objectIds.includes(id))
    : [];
  const targetSlots = isTargetSelection ? waitingFor.data.target_slots : [];
  const selection = isTargetSelection ? waitingFor.data.selection : null;
  const currentTargetSlot = isCopyRetarget
    ? (waitingFor.data.current_slot ?? 0)
    : (selection?.current_slot ?? 0);
  const activeSlot = targetSlots[currentTargetSlot];
  // CR 115.6: an optional slot may be declined. A copy announcement's decline
  // permission is engine-derived (`can_decline`); the prompt only renders it.
  const isOptionalCurrentSlot = isCopyRetarget
    ? waitingFor.data.target_slots[currentTargetSlot]?.can_decline === true
    : activeSlot?.optional === true;
  // CR 601.2c: display-only hint that this slot is announced by a non-controller
  // ("of an opponent's choice", e.g. Volcanic Offering). The engine routes the
  // prompt's `WaitingFor.player` to that announcer — who is exactly the viewer of
  // this prompt — so the slot is labelled whenever it carries any `chooser`.
  // This only labels the slot; no game logic in the client.
  const isOpponentChosenSlot = activeSlot?.chooser != null;
  // CR 115.1: a player is a legal target like any other. The board has no
  // clickable object for a player, so the prompt lists every legal player
  // target as its own control instead of relying on the seat chrome alone.
  // `getWaitingForPlayerChoiceIds` is the shared player-axis projection for
  // these two click prompts; other variants keep their existing
  // no-player-controls rendering rather than gaining new targets here.
  const legalPlayerTargets = (isTargetSelection || isChooseObjectsSinglePick)
    ? getWaitingForPlayerChoiceIds(waitingFor)
    : [];
  const sourceId = boardChoice?.sourceId ?? (
    waitingFor?.type === "TriggerTargetSelection"
      ? waitingFor.data.source_id
      : waitingFor?.type === "TargetSelection"
        ? waitingFor.data.pending_cast?.object_id
        : waitingFor?.type === "ExploreChoice"
          ? waitingFor.data.source_id
        : waitingFor?.type === "PopulateChoice"
          ? waitingFor.data.source_id
        : waitingFor?.type === "ReturnAsAuraTarget"
          ? waitingFor.data.source_id
        : waitingFor?.type === "ChooseTokenHost"
          ? waitingFor.data.source_id
        : undefined
  );
  const sourceName = sourceId != null ? objects?.[sourceId]?.name : undefined;
  // CR 509.4: the blocking token is the prompt's subject. Only a visible,
  // face-up object's public name is shown; a hidden or absent name keeps the
  // unnamed wording rather than inventing one.
  const blockingToken = isEntryBlockingAttackerChoice
    ? objects?.[waitingFor.data.object_id]
    : undefined;
  const blockingTokenName = blockingToken != null
    && blockingToken.face_down !== true
    && blockingToken.display_visible_to_viewer !== false
    && blockingToken.name !== HIDDEN_CARD_NAME
    && blockingToken.name.trim() !== ""
    ? blockingToken.name
    : undefined;

  const targetPrompt = buildTargetPrompt({
    waitingFor: isTargetSelection ? waitingFor : null,
    targetKind,
    activeSlot,
    targetSlots,
    selection,
    t,
  });

  // CR 700.2 / CR 601.2b: for a modal spell or ability the engine attaches a
  // per-slot mode label, so the player knows which chosen mode the current
  // target belongs to. It qualifies the instruction from the caption line
  // rather than sharing the instruction's line — see the bar's comment in TargetingOverlay.
  // A slot with no legal targets is skipped (CR 700.2c): the engine surfaces no
  // target for it, so the instruction is a status message and not a prompt
  // there, and there is nothing for the mode to qualify.
  const activeModeLabel =
    isTargetSelection && selection && activeSlot != null && activeSlot.legal_targets.length > 0
      ? waitingFor.data.mode_labels?.[selection.current_slot] ?? undefined
      : undefined;

  // CR 601.2d + CR 603.3d: both spell target selection and triggered target
  // selection can carry several slots — Inferno Titan's "divided as you choose
  // among one, two, or three targets" surfaces three. Issue #3681 is what this
  // exists for: a prompt naming only the kind let players commit one target
  // and stop, not knowing more were required. It qualifies from the caption
  // line rather than the instruction because appended to the longest localized
  // nouns it forced a second line at phone widths — see the bar's comment in TargetingOverlay.
  const slotProgress = selection && targetSlots.length > 1
    ? t("targeting.slotProgress", {
        current: Math.min(selection.current_slot + 1, targetSlots.length),
        total: targetSlots.length,
      })
    : undefined;

  const triggerDescription = waitingFor?.type === "TriggerTargetSelection" && waitingFor.data.description
    ? renderDescription(waitingFor.data.description, sourceName ?? "this")
    : undefined;
  const triggerDamageAmount = waitingFor?.type === "TriggerTargetSelection"
    ? triggerDamageAmountForPrompt(waitingFor.data.trigger_event, waitingFor.data.trigger_events)
    : null;
  const spellTargetDescription = waitingFor?.type === "TargetSelection" && waitingFor.data.pending_cast.ability.description
    ? renderDescription(waitingFor.data.pending_cast.ability.description, sourceName ?? "this")
    : undefined;
  const enginePrompt = triggerDescription ?? spellTargetDescription;
  const shown = canActForWaitingState && (isTargetSelection || isCopyTargetChoice ||
    isCopyRetarget || isExploreChoice || isEquipTarget || isPopulateChoice || isReturnAsAuraTarget ||
    isChooseTokenHost || isEntryBlockingAttackerChoice || isChooseObjectsSinglePick || isRetargetChoice ||
    isTapCreatureChoice || isBoardChoice);

  useEffect(() => {
    if (picksFor !== waitingFor) {
      picksFor = waitingFor;
      clearSelectedCards();
    }
    return () => {
      // The view that took this one's place is mounted by now and goes on with the picks.
      if (takenOver()) return;
      picksFor = undefined;
      if (isBoardChoice) clearSelectedCards();
    };
  }, [clearSelectedCards, isBoardChoice, takenOver, waitingFor]);

  if (!shown) return null;

  const overlayPrompt = isCopyTargetChoice
    ? t("targeting.choosePermanentToCopy")
    : isCopyRetarget
      ? (() => {
          const slots = waitingFor.data.target_slots;
          const hasCurrent = slots.every((slot) => slot.current != null);
          return slots.length > 1
            ? (hasCurrent
                ? t("targeting.retargetCopySlot", { current: Math.min(currentTargetSlot + 1, slots.length), total: slots.length })
                : t("targeting.chooseTargetForCopySlot", { current: Math.min(currentTargetSlot + 1, slots.length), total: slots.length }))
            : hasCurrent ? t("targeting.chooseNewTargetForCopy") : t("targeting.chooseTargetForCopy");
        })()
      : isExploreChoice
        ? t("targeting.chooseCreatureToExplore")
        : isPopulateChoice
          ? t("targeting.chooseCreatureTokenToPopulate")
          : isReturnAsAuraTarget
            ? t("targeting.chooseReturnAsAuraTarget")
            : isChooseTokenHost
              ? t("targeting.chooseTokenHost")
            : isEntryBlockingAttackerChoice
              ? (blockingTokenName != null
                  ? t("targeting.chooseBlockingAttacker", { name: blockingTokenName })
                  : t("targeting.chooseBlockingAttackerUnnamed"))
            : isChooseObjectsSinglePick
              ? (waitingFor.data.min === 0
                  ? t("targeting.chooseUpToOneHighlighted")
                  : t("targeting.chooseOneHighlighted"))
            : isRetargetChoice
              ? (retargetSpellName
                  ? t("targeting.chooseNewTargetForSpell", { spell: retargetSpellName })
                  : t("targeting.chooseNewTarget"))
              : isEquipTarget
                ? t("targeting.chooseCreatureToEquip")
                : boardChoice
                  ? boardChoicePrompt(boardChoice, selectedBoardChoiceIds, objects, t)
                  : isTapCreatureChoice
                    ? tapCostPrompt(waitingFor.data.choices, waitingFor.data.count, objects, t)
                    : targetPrompt ?? (
                      targetSlots.length > 1
                        ? t("targeting.chooseTargetOf", { current: Math.min(currentTargetSlot + 1, targetSlots.length), total: targetSlots.length })
                        : t("targeting.chooseTarget")
                      );
  const namesTarget = targetPrompt !== null && overlayPrompt === targetPrompt && activeSlot?.legal_targets.length !== 0;
  const affectedObject = boardChoice?.affectedObject != null
    ? objects?.[boardChoice.affectedObject]
    : undefined;

  // Everything that qualifies the instruction without being the instruction.
  // The overlay's one caption line truncates from the tail at narrow widths,
  // so the order is what survives first. The slot progress leads, and first is
  // the one position that never elides: it is the shortest entry, the only one
  // that is never recoverable from anything else on screen, and the only one
  // whose absence is a shipped regression (#3681). Then the rest of the short,
  // bounded entries: the source names the thing asking, the damage amount is
  // the stake of the choice, the chooser names who announces the slot. The two
  // entries of unbounded engine prose come last, mode label before description
  // — the description is the whole ability text and the overlay's disclosure
  // opens that in full anyway, whereas nothing else on screen restates which
  // mode the current slot belongs to.
  const caption: TargetingCaption[] = [];
  if (slotProgress) caption.push({ kind: "slot", text: slotProgress });
  if (sourceName) caption.push({ kind: "source", text: sourceName });
  if (triggerDamageAmount != null) {
    caption.push({ kind: "damage", text: t("targeting.triggerDamageAmount", { amount: triggerDamageAmount }) });
  }
  if (isOpponentChosenSlot) caption.push({ kind: "chooser", text: t("targeting.opponentChoice") });
  if (activeModeLabel) caption.push({ kind: "mode", text: renderDescription(activeModeLabel, sourceName ?? "this") });
  if (enginePrompt) caption.push({ kind: "description", text: enginePrompt });

  const cancelAction = boardChoice
    ? boardChoice.cancelAction
    : waitingFor?.type === "TargetSelection" || isEquipTarget
        || (isTapCreatureChoice && waitingFor.data.resume.type === "Spell")
      ? { type: "CancelCast" as const }
      : undefined;
  const skipAction = boardChoice
    ? boardChoice.skipAction
    : isOptionalCurrentSlot || canSkipObjectChoice
      ? { type: "ChooseTarget" as const, data: { target: null } }
      : undefined;

  return {
    text: overlayPrompt,
    sentence: namesTarget ? t("solo.table.decide.choose", { what: overlayPrompt }) : overlayPrompt,
    effect: boardChoice?.effectDescription || null,
    protects: affectedObject ? t("boardChoice.prompt.protectedObject", { object: affectedObject.name }) : null,
    caption,
    priorChoices: boardChoice?.priorChoices ?? [],
    players: legalPlayerTargets.map((player) => ({
      ...decisionButton(
        t("targeting.choosePlayerTarget", { name: getPlayerDisplayName(player, localPlayerId) }),
        () => void dispatch({ type: "ChooseTarget", data: { target: { Player: player } } }),
      ),
      player,
    })),
    cancel: cancelAction && canCancel
      ? decisionButton(t("common:actions.cancel"), () => void dispatch(cancelAction))
      : null,
    confirm: boardChoice
      ? isBoardChoiceImmediate(boardChoice) ? null : {
          ...decisionButton(
            boardChoiceConfirmLabel(boardChoice, selectedBoardChoiceIds, objects, t),
            () => void dispatch(buildBoardChoiceAction(boardChoice, selectedBoardChoiceIds)),
            !canConfirmBoardChoice(boardChoice, selectedBoardChoiceIds, objects),
          ),
          intent: boardChoice.intent,
        }
      : isTapCreatureChoice ? {
          ...decisionButton(
            t("targeting.confirmTap", { selected: selectedCardIds.length, count: waitingFor.data.count }),
            () => void dispatch({ type: "SelectCards", data: { cards: selectedCardIds } }),
            // The engine supplies the legal payment range; an X-style tap cost has
            // min_count < count, so any in-range selection confirms.
            selectedCardIds.length < waitingFor.data.min_count ||
              selectedCardIds.length > waitingFor.data.count,
          ),
          intent: "tap",
        } : null,
    skip: skipAction
      ? decisionButton(boardChoice ? boardChoiceSkipLabel(boardChoice, t) : t("targeting.skip"), () => void dispatch(skipAction))
      : null,
    keep: (isCopyRetarget ? copyRetargetKeepControls ?? [] : []).map((control) => ({
      ...decisionButton(t(COPY_RETARGET_KEEP_LABEL_KEY[control.label]), () => void dispatch(control.action)),
      keeps: control.action.type === "KeepAllCopyTargets" ? "all" : "one",
    })),
  };
}

function triggerDamageAmountForPrompt(
  triggerEvent: GameEvent | undefined,
  triggerEvents: GameEvent[] | undefined,
): number | null {
  const event = triggerEvent ?? (triggerEvents?.length === 1 ? triggerEvents[0] : undefined);
  if (!event) return null;

  switch (event.type) {
    case "DamageDealt":
      return event.data.amount;
    case "CombatDamageDealtToPlayer":
      return event.data.total_damage;
    default:
      return null;
  }
}

type TargetingPromptParams = {
  waitingFor: {
    type: "TargetSelection" | "TriggerTargetSelection" | "ExploreChoice" | "CopyTargetChoice" | "PayCost";
    data: {
      target_slots?: { legal_targets: { Object?: number; Player?: number }[]; optional?: boolean }[];
      mode_labels?: (string | null)[];
      selection?: { current_slot: number };
      player?: number;
    };
  } | null;
  targetKind: TargetChoiceKind | undefined;
  activeSlot: { legal_targets: { Object?: number; Player?: number }[]; optional?: boolean } | undefined;
  targetSlots: { legal_targets: { Object?: number; Player?: number }[]; optional?: boolean }[];
  selection: { current_slot: number } | null;
  t: TFunction<"game">;
};

function buildTargetPrompt({
  waitingFor,
  targetKind,
  activeSlot,
  targetSlots,
  selection,
  t,
}: TargetingPromptParams): string | null {
  if (!waitingFor) return null;
  if (waitingFor.type !== "TargetSelection" && waitingFor.type !== "TriggerTargetSelection") return null;
  if (!selection) return null;

  if (!activeSlot) return null;
  if (activeSlot.legal_targets.length === 0) {
    return t("targeting.noLegalTargets");
  }

  // The engine classifies the offer (CR 115.1); absent means no live
  // announcement to name. Fall back to the generic caption rather than
  // re-inferring — re-inference is the defect #7692 removed.
  if (!targetKind) return null;
  const frame: TargetFrame = selection && targetSlots.length === 1 && activeSlot.optional ? "upToOne" : "one";

  // The phrase alone: it is the only part that says WHAT the player has to pick,
  // and it is the whole of this line. Nothing else joins it — not the mode
  // label, not the slot counter — because both pushed the longest localized
  // phrases onto a second line, and a second line is both what put the block
  // over the opponent-HUD rail and what makes it eat a quarter more of a phone
  // screen. Both qualify from the caption line instead. The bar's comment
  // in TargetingOverlay carries the measurements.
  return targetPhrase(targetKind, frame, t);
}

/**
 * CR 115.1 + CR 115.4: render the phrase the ENGINE classified, in the frame
 * the slot's optionality selects. This function inspects no game object and
 * reasons about no grammar — it maps a discriminant and a frame to an i18n key,
 * and the catalog holds the article, the gender and the case. All
 * classification lives in `engine::game::derived_views::target_choice_kind`.
 */
function targetPhrase(kind: TargetChoiceKind, frame: TargetFrame, t: TFunction<"game">): string {
  const phrase = (slug: TargetNounSlug): string => {
    const key: TargetPhraseKey = `targeting.${frame}.${slug}`;
    return t(key);
  };

  switch (kind.type) {
    case "Players":
      return phrase("player");
    case "Objects":
      return phrase(TARGET_NOUN_SLUG[kind.data.category]);
    // ONE `orPlayer` key per frame, not one per noun: the second conjunct
    // depends only on "player"'s gender and the case the frame governs, and
    // both are fixed once the frame is. i18next interpolates; nothing here
    // concatenates.
    //
    // Polish gets away with a single "{{noun}} lub gracza" across BOTH frames
    // only because `gracz` is SYNCRETIC — its genitive and its animate
    // accusative are both `gracza`. One string is carrying two cases by
    // coincidence, and it breaks the moment the second conjunct is any noun
    // but `gracz`.
    //
    // The `upToOne` x `orPlayer` cell — 14 authored strings — is exercised by
    // no test because no printed card appears to reach it: searching the
    // `oracle_text` of all 35,798 cards in data/card-data.json case-folded,
    // /up to one target (\w+ ){0,3}or player/ matches 0 cards and /up to one
    // any target/ matches 0, against live positive controls of 916 cards for
    // /any target/ and 651 for /up to one target/ in that same search — which
    // makes the gap a corpus observation about today's printings rather than
    // an oversight, and NOT a guarantee that the cell is unreachable.
    case "ObjectsAndPlayers": {
      const key: TargetOrPlayerKey = `targeting.${frame}.orPlayer`;
      return t(key, {
        noun: phrase(TARGET_NOUN_SLUG[kind.data.category]),
      });
    }
  }
}

/** "Tap 2 untapped creatures" where the engine offers creatures alone, else "… permanents"
 *  (Command Bridge, a cost that taps artifacts). */
function tapCostPrompt(
  choices: number[],
  count: number,
  objects: Record<number, GameObject> | undefined,
  t: TFunction<"game">,
): string {
  const creatures = choices.every((id) => objects?.[id]?.card_types.core_types.includes("Creature"));
  return t(creatures ? "targeting.tapUntappedCreatures" : "targeting.tapUntappedPermanents", { count });
}

function boardChoicePrompt(
  choice: BoardChoiceView,
  selectedIds: number[],
  objects: Record<number, GameObject> | undefined,
  t: TFunction<"game">,
): string {
  if (choice.blightCounters !== undefined) {
    return t("boardChoice.prompt.blightCounters", { count: choice.blightCounters });
  }
  if (choice.putCounters !== undefined) {
    return t("boardChoice.prompt.putCounters", {
      count: choice.putCounters.count,
      counter: formatCounterType(choice.putCounters.counterType),
    });
  }
  const action = t(`boardChoice.actions.${choice.intent}`);
  switch (choice.selection.type) {
    case "single":
      return t("boardChoice.prompt.single", { action });
    case "exactCount":
      if (choice.intent === "tap") {
        return tapCostPrompt(choice.objectIds, choice.selection.count, objects, t);
      }
      return t("boardChoice.prompt.exactCount", {
        action,
        count: choice.selection.count,
      });
    case "rangeCount":
      return choice.selection.min > 0
        ? t("boardChoice.prompt.rangeCount", {
            action,
            min: choice.selection.min,
            count: choice.selection.max,
          })
        : t("boardChoice.prompt.upToCount", {
            action,
            count: choice.selection.max,
          });
    case "totalPowerAtLeast":
      return t("boardChoice.prompt.totalPower", {
        action,
        selected: boardChoiceSelectedPower(choice, selectedIds, objects),
        required: choice.selection.power,
      });
    case "totalPowerAtMost":
      return t("boardChoice.prompt.totalPowerAtMost", {
        action,
        selected: boardChoiceSelectedPower(choice, selectedIds, objects),
        max: choice.selection.power,
      });
  }
}

function boardChoiceConfirmLabel(
  choice: BoardChoiceView,
  selectedIds: number[],
  objects: Record<number, GameObject> | undefined,
  t: TFunction<"game">,
): string {
  switch (choice.selection.type) {
    case "single":
      return t("boardChoice.confirm");
    case "exactCount":
      if (choice.intent === "tap") {
        return t("targeting.confirmTap", {
          selected: selectedIds.length,
          count: choice.selection.count,
        });
      }
      if (choice.intent === "sacrifice") {
        return t("targeting.confirmSacrifice", {
          selected: selectedIds.length,
          count: choice.selection.count,
        });
      }
      return t("boardChoice.confirmCount", {
        selected: selectedIds.length,
        count: choice.selection.count,
      });
    case "rangeCount":
      // A keep with nothing selected is a real choice (it sacrifices the
      // rest), so it reads "Confirm (0/N)", never "Skip".
      if (selectedIds.length === 0 && choice.selection.min === 0 && choice.intent !== "keep") {
        return t("boardChoice.skip");
      }
      if (choice.intent === "sacrifice") {
        return t("targeting.confirmSacrifice", {
          selected: selectedIds.length,
          count: choice.selection.max,
        });
      }
      return t("boardChoice.confirmCount", {
        selected: selectedIds.length,
        count: choice.selection.max,
      });
    case "totalPowerAtLeast":
      return t("boardChoice.confirmPower", {
        selected: boardChoiceSelectedPower(choice, selectedIds, objects),
        required: choice.selection.power,
      });
    case "totalPowerAtMost":
      return t("boardChoice.confirmPowerAtMost", {
        selected: boardChoiceSelectedPower(choice, selectedIds, objects),
        max: choice.selection.power,
      });
  }
}

function boardChoiceSkipLabel(choice: BoardChoiceView, t: TFunction<"game">): string {
  switch (choice.skipLabel) {
    case "decline":
      return t("gamePage.unlessPayment.dontPay");
    case "keepTapped":
      return t("gamePage.untap.keepTapped");
    case undefined:
      return t("boardChoice.skip");
  }
}
