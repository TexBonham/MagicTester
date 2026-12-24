import {
  useContext,
  memo,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { createPortal } from "react-dom";
import { useTranslation } from "react-i18next";
import { useReducedMotion } from "framer-motion";
import { useIsCompactHeight } from "../../hooks/useIsCompactHeight.ts";
import { usePerspectivePlayerId } from "../../hooks/usePlayerId.ts";
import { attackSlidePx, attackStepPx, useAttackRoom } from "../../animation/attackSlide.ts";

import type { GameObject, ObjectId } from "../../adapter/types.ts";
import { ATTACK_MARK, ATTACK_RING, BLOCK_MARK, BLOCK_RING, TARGET_MARK } from "../../viewmodel/boardAffordance.ts";
import { usePilePicker, type PilePick } from "../../game/board/usePilePicker.ts";
import { dispatchAction } from "../../game/dispatch.ts";
import { useBlockDraft } from "../../game/choiceDraft.ts";
import { useGameStore } from "../../stores/gameStore.ts";
import type { GroupedPermanent as GroupedPermanentType } from "../../viewmodel/battlefieldProps";
import {
  boardChoiceMaxSelection,
  boardChoiceSelectedPower,
  buildBoardChoiceAction,
  canConfirmBoardChoice,
} from "../../viewmodel/gameStateView.ts";
import { usePreferencesStore } from "../../stores/preferencesStore.ts";
import { useUiStore } from "../../stores/uiStore.ts";
import { blockersByAttacker } from "../../utils/combat.ts";
import { useBoardInteractionState } from "./BoardInteractionContext.tsx";
import { MeldedCardFrame } from "./MeldedCardFrame.tsx";
import { permanentTapAngle, tapRestOverhangCss, TILTED_CARD_Z_INDEX } from "./tapGeometry.ts";
import { TapRoomContext, useTiltHold } from "./useTiltHold.ts";
import { PermanentCard } from "./PermanentCard.tsx";
import { type GroupRenderMode, groupStaggerPx, type BattlefieldRowType } from "./groupRenderMode.ts";
import { KEEP_SCALED_TAP_SIZE, KEEP_TAP_SIZE } from "./useFitSeatZoom.ts";

interface GroupedPermanentProps {
  group: GroupedPermanentType;
  rowType: BattlefieldRowType;
  renderMode: GroupRenderMode;
  /** A fitted lane can show a participating copy without losing the group's coverage. */
  representativeId?: ObjectId;
  /** A mixed fallback front represents the group without advancing its members. */
  pileAttack?: "advancing" | "stationary";
  /** This row is the viewer's lowest battlefield row, the one against the hand strip. */
  viewerBottomRow?: boolean;
  /** The player's own expansion is open and may be collapsed right now. */
  canCollapse?: boolean;
  onExpand: () => void;
}

type PilePickBy<Asks extends PilePick["asks"], Mode extends PilePick["mode"] = PilePick["mode"]> =
  Extract<PilePick, { asks: Asks; mode: Mode }>;

/** An expanded or staggered group: each card takes its own clicks. */
const NO_PILE: readonly ObjectId[] = [];

const COLLAPSED_PICKER_WIDTH_PX = 208;
const COLLAPSED_PICKER_GAP_PX = 8;
const COLLAPSED_PICKER_VIEWPORT_PADDING_PX = 8;

interface CollapsedPickerPosition {
  top: number | "auto";
  bottom: number | "auto";
  left: number;
  width: number;
  maxHeight: number;
}

export const GroupedPermanentDisplay = memo(function GroupedPermanentDisplay({
  group,
  rowType,
  renderMode,
  representativeId = group.ids[0],
  pileAttack = "advancing",
  viewerBottomRow = false,
  canCollapse = true,
  onExpand,
}: GroupedPermanentProps) {
  const { t } = useTranslation("game");
  const [pickerOpen, setPickerOpen] = useState(false);
  const collapsedAnchorRef = useRef<HTMLDivElement | null>(null);
  const { offer, assignments: blockerAssignments } = useBlockDraft();
  const battlefieldCardDisplay = usePreferencesStore((s) => s.battlefieldCardDisplay);
  const tapRotation = usePreferencesStore((s) => s.tapRotation);
  const isCompactHeight = useIsCompactHeight();
  const groupTilted = useTiltHold(group.representative?.tapped ? 1 : 0) > 0;
  const groupHoldsTapRoom = useContext(TapRoomContext) || groupTilted;
  const combatMode = useUiStore((s) => s.combatMode);
  const selectedAttackers = useUiStore((s) => s.selectedAttackers);
  const pendingBlocker = useUiStore((s) => (offer ? s.pendingBlocker : null));
  const selectedCardIds = useUiStore((s) => s.selectedCardIds);
  const gameObjects = useGameStore((s) => s.gameState?.objects);
  const manaPaymentPreviewSourceIds = useGameStore((s) => s.manaPaymentPreviewSourceIds);
  const { committedAttackerIds, committedBlockerIds } = useBoardInteractionState();
  const perspectivePlayerId = usePerspectivePlayerId();
  const compact = isCompactHeight;
  const reduced = useReducedMotion() === true;
  const animationSpeed = usePreferencesStore((s) => s.animationSpeedMultiplier);
  const pileStill = reduced || !(animationSpeed > 0);
  const pileObject = gameObjects?.[representativeId];
  // The viewer's own bottom row sits against the hand strip: draw main's overhanging badge above the card there,
  // and keep the on-art badge everywhere else (opponents' rows, the viewer's higher rows, creature piles).
  const drawOverhangCountBadge = viewerBottomRow && pileObject?.controller === perspectivePlayerId;
  // Only a counted pile moves as one object. Expanded/staggered members use
  // PermanentCard's own clearance-limited attack step.
  const pileAttacking = pileAttack === "advancing" && renderMode === "collapsed" && group.ids.every(id => committedAttackerIds.has(id)
    || (combatMode === "attackers" && selectedAttackers.includes(id)));
  // What is measured is the pile's card, which turns inside the pile; the wrapper around it is what steps.
  const pileCardRef = useRef<HTMLElement | null>(null);
  const setPileVisual = useCallback((visual: HTMLDivElement | null) => {
    pileCardRef.current = visual?.querySelector<HTMLElement>("[data-permanent-card]") ?? null;
  }, []);
  const pileDirection = pileObject?.controller === perspectivePlayerId ? -1 : 1;
  const pileAngle = permanentTapAngle(compact, tapRotation);
  // Measured as a single card is: already turned when a small tilt arrives with the declaration.
  const { room: pileRoom } = useAttackRoom(pileCardRef, pileAttacking, pileDirection, pileObject?.tapped || pileAngle <= 45 ? pileAngle : 0);
  const pileStep = attackStepPx(pileRoom, attackSlidePx(compact));
  const pileTransform = pileAttacking ? `translateY(${pileDirection * pileStep}px)` : undefined;

  const pick = usePilePicker(renderMode === "collapsed" ? group.ids : NO_PILE);

  useEffect(() => {
    if (!pick) setPickerOpen(false);
  }, [pick]);

  const selectedAttackerCount = group.ids.filter((id) => selectedAttackers.includes(id)).length;
  const selectedTapCount = group.ids.filter((id) => selectedCardIds.includes(id)).length;
  const assignedBlockerCount = group.ids.filter((id) => blockerAssignments.has(id)).length;
  const committedAttackerCount = group.ids.filter((id) => committedAttackerIds.has(id)).length;
  const directBlockers = useMemo(
    () => blockersByAttacker(blockerAssignments),
    [blockerAssignments],
  );
  // Distinct pile members with a direct blocker selection. A band-mate can
  // also be blocked by the engine without a direct selection here (CR 702.22h).
  const directBlockTargetCount = combatMode === "blockers"
    ? group.ids.filter((id) => directBlockers.has(id)).length
    : 0;
  const canOpenPicker = pick !== null;
  const countTouchClass = `touch-hit touch-group-count${battlefieldCardDisplay === "art_crop" ? " touch-group-count-art" : ""}`;

  const committedBlockerCount = group.ids.filter((id) => committedBlockerIds.has(id)).length;
  const hasPendingBlocker = combatMode === "blockers"
    && pendingBlocker !== null && group.ids.includes(pendingBlocker);
  const aggregateRingClass =
    selectedAttackerCount > 0 || committedAttackerCount > 0
      ? ATTACK_RING
      : assignedBlockerCount > 0 || committedBlockerCount > 0 || hasPendingBlocker
        ? BLOCK_RING
      : selectedTapCount > 0
        ? "ring-2 ring-emerald-400 shadow-[0_0_14px_4px_rgba(52,211,153,0.55)]"
        : pick?.mode === "attackers"
          ? ATTACK_MARK
          : pick?.mode === "blockers"
            ? BLOCK_MARK
        : canOpenPicker
          ? TARGET_MARK
          : "";

  if (renderMode === "single") {
    // SHOULD-FIX #1 (singleton trap): getGroupRenderMode returns "single" for
    // count <= 1, which normally renders no count badge. The ∞ semantics are
    // COUNT-INDEPENDENT (an accepted object-growth pile is ∞ regardless of how many
    // members are currently visible), so a single-member pile must still show ∞.
    if (group.isUnboundedPile) {
      return (
        <div className="relative" data-board-surface="">
          <PermanentCard objectId={representativeId} />
          <span className="game-scaled-chrome absolute left-1 top-1 z-30 flex h-5 w-5 items-center justify-center rounded-full bg-black/80 text-[10px] font-bold text-white ring-1 ring-gray-500">
            ∞
          </span>
        </div>
      );
    }
    if (group.representative?.isMelded) {
      return (
        <MeldedCardFrame>
          <PermanentCard objectId={representativeId} />
        </MeldedCardFrame>
      );
    }
    return <PermanentCard objectId={representativeId} />;
  }

  if (renderMode === "expanded") {
    return (
      <div
        className="relative flex flex-wrap items-end gap-1"
        data-board-surface=""
        // Cards of an expanded tapped group that wrap onto a second line keep the tilt's block overhang between the lines.
        style={groupTilted
          ? { rowGap: `calc(0.25rem + 2 * ${tapRestOverhangCss(battlefieldCardDisplay === "art_crop" ? "--art-crop" : "--card", permanentTapAngle(isCompactHeight, tapRotation), 1).block})` }
          : undefined}
      >
        {group.ids.map((id) => (
          <PermanentCard key={id} objectId={id} />
        ))}
        {/* Collapse affordance anchored to the same screen position the
            expand badge occupied before expansion, so users return to a
            stacked group via the spot they clicked to expand it. Combat can
            force a group open; then there is no manual expansion to close. */}
        {canCollapse && (
          <button
            type="button"
            onClick={onExpand}
            style={KEEP_SCALED_TAP_SIZE}
            className={`${countTouchClass} game-scaled-chrome absolute left-1 top-1 z-30 flex h-5 w-5 items-center justify-center rounded-full bg-black/80 text-[10px] font-bold text-white ring-1 ring-gray-500 transition-colors hover:bg-black`}
            aria-label={t("permanent.collapseGroup", { name: group.name })}
            title={t("permanent.collapseGroup", { name: group.name })}
          >
            {group.isUnboundedPile ? "∞" : group.count}
          </button>
        )}
      </div>
    );
  }

  if (renderMode === "collapsed") {
    // The count is drawn on the card, at the top-left of its art just below the name bar: clear of the name, mana cost, power and
    // toughness and counters, and never past the row it sits in (the rows of lands and artifacts scroll, and cut off what reaches
    // outside a card). It is sized with the card and keeps a 44px target under a finger. The viewer's own bottom row instead draws
    // main's overhanging badge above the card, clear of the hand strip, as a sibling of the card rather than through pileCount.
    const countSize = `clamp(14px, calc(${battlefieldCardDisplay === "art_crop" ? "var(--art-crop-h) * 0.3" : "var(--card-h) * 0.13"}), 28px)`;
    const countBadge = (
      <button
        type="button"
        data-pile-count-button=""
        // The card's long-press handler captures the pointer on pointerdown, which would send the
        // press's pointerup and click to the card instead of this button. Keep the press on the button.
        onPointerDown={(event) => event.stopPropagation()}
        onClick={(event) => {
          event.stopPropagation();
          onExpand();
        }}
        className="relative z-40 flex items-center justify-center rounded-full bg-black font-extrabold leading-none text-white ring-[1.5px] ring-white/80 shadow-[0_2px_8px_rgba(0,0,0,0.65)] transition-transform hover:scale-105 [@media(pointer:coarse)]:before:absolute [@media(pointer:coarse)]:before:left-1/2 [@media(pointer:coarse)]:before:top-1/2 [@media(pointer:coarse)]:before:h-[calc(44px/(var(--seat-zoom,1)*var(--row-zoom,1)))] [@media(pointer:coarse)]:before:w-[calc(44px/(var(--seat-zoom,1)*var(--row-zoom,1)))] [@media(pointer:coarse)]:before:-translate-x-1/2 [@media(pointer:coarse)]:before:-translate-y-1/2 [@media(pointer:coarse)]:before:content-['']"
        style={{ height: countSize, minWidth: countSize, paddingInline: `calc(${countSize} * 0.18)`, fontSize: `calc(${countSize} * 0.5)` }}
        aria-label={t("permanent.expandGroup", { name: group.name })}
      >
        {group.isUnboundedPile ? "∞" : `×${group.count}`}
      </button>
    );
    return (
      <div ref={collapsedAnchorRef} data-group-shell="" className={`relative ${canOpenPicker ? "z-40" : ""}`} data-board-surface="">
        <div ref={setPileVisual} data-group-visual="" className="relative flex"
          style={{ transform: pileTransform, transition: pileStill ? "none" : "transform 220ms cubic-bezier(.3,.8,.3,1)" }}>
          <PermanentCard
            objectId={representativeId}
            coveredIds={group.ids}
            movesWithPile
            pileRingClass={aggregateRingClass}
            pileCount={drawOverhangCountBadge ? undefined : countBadge}
            pileAttack={pileAttacking ? "advancing" : "stationary"}
            onPrimaryClickOverride={canOpenPicker ? () => setPickerOpen(true) : undefined}
          />
          {drawOverhangCountBadge && (
            <button
              type="button"
              data-pile-count-button=""
              data-pile-count-overhang=""
              // The card's long-press handler captures the pointer on pointerdown, which would send the
              // press's pointerup and click to the card instead of this button. Keep the press on the button.
              onPointerDown={(event) => event.stopPropagation()}
              onClick={(event) => {
                event.stopPropagation();
                onExpand();
              }}
              className="absolute -left-3 -top-3 z-40 flex h-8 min-w-8 items-center justify-center rounded-full bg-black px-1.5 text-sm font-extrabold text-white ring-2 ring-white/80 shadow-[0_2px_8px_rgba(0,0,0,0.65)] transition-transform hover:scale-105"
              style={KEEP_TAP_SIZE}
              aria-label={t("permanent.expandGroup", { name: group.name })}
            >
              {group.isUnboundedPile ? "∞" : `×${group.count}`}
            </button>
          )}
        </div>
        {canOpenPicker && (
          <button
            type="button"
            onClick={(event) => {
              event.stopPropagation();
              setPickerOpen((open) => !open);
            }}
          style={KEEP_SCALED_TAP_SIZE}
            className="game-scaled-chrome absolute -bottom-2 left-1/2 z-40 -translate-x-1/2 rounded-full bg-amber-400 px-2 py-0.5 text-[10px] font-extrabold uppercase leading-none text-black ring-1 ring-black/40 shadow-[0_2px_8px_rgba(0,0,0,0.55)] transition-transform hover:scale-105 hover:bg-amber-300 [@media(pointer:coarse)]:before:absolute [@media(pointer:coarse)]:before:left-1/2 [@media(pointer:coarse)]:before:top-1/2 [@media(pointer:coarse)]:before:h-[44px] [@media(pointer:coarse)]:before:w-full [@media(pointer:coarse)]:before:min-w-[44px] [@media(pointer:coarse)]:before:-translate-x-1/2 [@media(pointer:coarse)]:before:-translate-y-1/2 [@media(pointer:coarse)]:before:content-['']"
            aria-label={t("permanent.chooseToken", { name: group.name })}
            aria-expanded={pickerOpen}
          >
            {t("permanent.pick")}
          </button>
        )}
        <CollapsedGroupBadges
          assignedBlockerCount={assignedBlockerCount}
          directBlockTargetCount={directBlockTargetCount}
          committedAttackerCount={committedAttackerCount}
          eligibleCount={pick?.eligibleIds.length ?? 0}
          selectedAttackerCount={selectedAttackerCount}
          selectedTapCount={selectedTapCount}
        />
        {pickerOpen && pick && (
          <CollapsedGroupPicker
            anchorEl={collapsedAnchorRef.current}
            pick={pick}
            name={group.name}
            onClose={() => setPickerOpen(false)}
          />
        )}
      </div>
    );
  }

  const staggerPx = groupStaggerPx(rowType);
  // Each member sits in its own stacking context, so the layer a small tilt takes (PermanentCard) must be on that wrapper too.
  const tiltLayer = groupTilted && permanentTapAngle(isCompactHeight, tapRotation) <= 45 ? TILTED_CARD_Z_INDEX : 0;

  return (
    <div
      className="relative"
      data-board-surface=""
      data-staggered-group=""
      style={{
        // Reserve width for staggered cards beyond the first. A tapped pile (its members share the tapped state) also reserves the
        // tilt overhang of its first and last card: each card is inset by one overhang (PermanentCard) and paints one past that.
        paddingRight: groupHoldsTapRoom
          ? `calc(${(group.count - 1) * staggerPx}px + 2 * ${tapRestOverhangCss(battlefieldCardDisplay === "art_crop" ? "--art-crop" : "--card", permanentTapAngle(isCompactHeight, tapRotation), 1).inline})`
          : `${(group.count - 1) * staggerPx}px`,
      }}
    >
      {/* Each card staggered to the right, last card on top */}
      {group.ids.map((id, i) => (
        <div
          key={id}
          className="absolute top-0"
          style={{
            left: `${i * staggerPx}px`,
            // A preview source must rise above unselected cards in this local
            // stacking context; its own outline cannot escape this wrapper.
            zIndex: tiltLayer + (manaPaymentPreviewSourceIds.includes(id) ? group.count + i : i),
          }}
        >
          <PermanentCard objectId={id} />
        </div>
      ))}

      {/* Invisible spacer sized to first card for layout. `invisible` keeps
          its size and tells anything measuring painted boxes (the first-run
          hint's yield) that it draws nothing. */}
      <div
        aria-hidden="true"
        className="invisible pointer-events-none"
        style={
          battlefieldCardDisplay === "art_crop"
            ? { width: "var(--art-crop-w)", height: "var(--art-crop-h)" }
            : { width: "var(--card-w)", height: "var(--card-h)" }
        }
      />

      {/* Count badge — orange glow during blocker mode to hint at expansion */}
      <button
        type="button"
        onClick={onExpand}
        className={`${countTouchClass} game-scaled-chrome absolute left-1 top-1 z-30 flex h-5 w-5 items-center justify-center rounded-full bg-black/80 text-[10px] font-bold text-white transition-colors hover:bg-black ${
          combatMode === "blockers"
            ? "ring-2 ring-sky-400 shadow-[0_0_8px_2px_rgba(56,189,248,0.6)]"
            : "ring-1 ring-gray-500"
        }`}
        style={KEEP_SCALED_TAP_SIZE}
        aria-label={`Expand ${group.name} group`}
      >
        {group.isUnboundedPile ? "∞" : group.count}
      </button>
    </div>
  );
});

interface CollapsedGroupBadgesProps {
  assignedBlockerCount: number;
  directBlockTargetCount: number;
  committedAttackerCount: number;
  eligibleCount: number;
  selectedAttackerCount: number;
  selectedTapCount: number;
}

function CollapsedGroupBadges({
  assignedBlockerCount,
  directBlockTargetCount,
  committedAttackerCount,
  eligibleCount,
  selectedAttackerCount,
  selectedTapCount,
}: CollapsedGroupBadgesProps) {
  const { t } = useTranslation("game");
  const actionCount = selectedAttackerCount || assignedBlockerCount || selectedTapCount;
  return (
    <div className="pointer-events-none absolute -right-2 top-1 z-40 flex flex-col items-end gap-1">
      {eligibleCount > 0 && (
        <span className="rounded bg-amber-500 px-1.5 py-0.5 text-[10px] font-bold leading-none text-black shadow">
          {t("permanent.eligibleCount", { count: eligibleCount })}
        </span>
      )}
      {committedAttackerCount > 0 && (
        <span className="rounded bg-orange-600 px-1.5 py-0.5 text-[10px] font-bold leading-none text-white shadow">
          {t("permanent.attackingCount", { count: committedAttackerCount })}
        </span>
      )}
      {directBlockTargetCount > 0 && (
        <span className="rounded bg-sky-600 px-1.5 py-0.5 text-[10px] font-bold leading-none text-white shadow">
          {t("permanent.directBlockTargetCount", { count: directBlockTargetCount })}
        </span>
      )}
      {actionCount > 0 && (
        <span className="rounded bg-white px-1.5 py-0.5 text-[10px] font-bold leading-none text-black shadow">
          {t("permanent.selectedCount", { count: actionCount })}
        </span>
      )}
    </div>
  );
}

interface CollapsedGroupPickerProps {
  anchorEl: HTMLElement | null;
  pick: PilePick;
  name: string;
  onClose: () => void;
}

function CollapsedGroupPicker({ anchorEl, pick, name, onClose }: CollapsedGroupPickerProps) {
  const { t } = useTranslation("game");
  const objects = useGameStore((s) => s.gameState?.objects);
  const [position, setPosition] = useState<CollapsedPickerPosition | null>(null);

  const updatePosition = useCallback(() => {
    if (!anchorEl) return;
    const rect = anchorEl.getBoundingClientRect();
    const viewportPadding = COLLAPSED_PICKER_VIEWPORT_PADDING_PX;
    const width = Math.max(
      0,
      Math.min(COLLAPSED_PICKER_WIDTH_PX, window.innerWidth - viewportPadding * 2),
    );
    const left = Math.max(
      viewportPadding,
      Math.min(
        rect.left + rect.width / 2 - width / 2,
        window.innerWidth - width - viewportPadding,
      ),
    );
    const spaceBelow = window.innerHeight - rect.bottom - COLLAPSED_PICKER_GAP_PX - viewportPadding;
    const spaceAbove = rect.top - COLLAPSED_PICKER_GAP_PX - viewportPadding;
    const openUp = spaceAbove > spaceBelow;
    const maxHeight = Math.max(0, openUp ? spaceAbove : spaceBelow);

    setPosition({
      top: openUp ? "auto" : rect.bottom + COLLAPSED_PICKER_GAP_PX,
      bottom: openUp ? window.innerHeight - rect.top + COLLAPSED_PICKER_GAP_PX : "auto",
      left,
      width,
      maxHeight,
    });
  }, [anchorEl]);

  useLayoutEffect(() => {
    updatePosition();
  }, [updatePosition]);

  useEffect(() => {
    if (!anchorEl) return undefined;
    window.addEventListener("resize", updatePosition);
    window.addEventListener("scroll", updatePosition, true);
    return () => {
      window.removeEventListener("resize", updatePosition);
      window.removeEventListener("scroll", updatePosition, true);
    };
  }, [anchorEl, updatePosition]);

  if (!anchorEl || !position) return null;

  return createPortal(
    <div
      className="fixed z-[160] overflow-y-auto overscroll-contain rounded border border-slate-500 bg-slate-950/95 p-2 text-xs text-white shadow-2xl"
      style={{
        top: position.top,
        bottom: position.bottom,
        left: position.left,
        width: position.width,
        maxHeight: position.maxHeight,
      }}
      onPointerDown={(event) => event.stopPropagation()}
      onClick={(event) => event.stopPropagation()}
    >
      <div className="mb-2 flex items-center justify-between gap-2">
        <span className="truncate font-semibold">{name}</span>
        <button
          type="button"
          className="rounded px-1 text-slate-300 hover:bg-slate-800 hover:text-white"
          onClick={onClose}
        >
          {t("permanent.close")}
        </button>
      </div>
      {pick.asks === "count" && (pick.mode === "boardChoice"
        ? <BoardChoiceGroupControls pick={pick} objects={objects} onClose={onClose} />
        : <CountPickerControls count={pick.picked} max={pick.max} onChange={pick.commit} />)}
      {pick.asks === "stacks" && <BlockTargetGroupControls pick={pick} objects={objects} />}
      {pick.asks === "member" && (pick.mode === "boardChoice"
        ? <BoardChoiceButton pick={pick} onClose={onClose} />
        : (
          <ObjectChoiceList
            eligibleIds={pick.eligibleIds}
            onChoose={(id) => {
              pick.commitOne(id);
              onClose();
            }}
          />
        ))}
    </div>,
    document.body,
  );
}

// Every eligible id in a collapsed group is visually identical to the others
// (same name, P/T, counters, keywords, tap/flip state — that's why they're
// stacked). Distinguishing them with a #1..#N list (the old UI) forced the
// player to pick among indistinguishable tokens, e.g. choosing which of five
// Food tokens to sacrifice. Both controls below resolve by quantity instead.

/** Immediate single pick: nothing to distinguish — resolve with one click on a
 *  labelled action button using the first eligible id. */
function BoardChoiceButton({ pick, onClose }: { pick: PilePickBy<"member", "boardChoice">; onClose: () => void }) {
  const { t } = useTranslation("game");
  return (
    <button
      type="button"
      className="w-full rounded bg-sky-700 px-2 py-1.5 font-bold text-white hover:bg-sky-600"
      onClick={() => {
        pick.commitOne(pick.eligibleIds[0]);
        onClose();
      }}
    >
      {t(`boardChoice.actions.${pick.choice.intent}`)}
    </button>
  );
}

interface BoardChoiceGroupControlsProps {
  pick: PilePickBy<"count", "boardChoice">;
  objects: Record<ObjectId, GameObject> | undefined;
  onClose: () => void;
}

/** Multi-select: a quantity stepper that maps to the first N eligible ids. */
function BoardChoiceGroupControls({ pick, objects, onClose }: BoardChoiceGroupControlsProps) {
  const { t } = useTranslation("game");
  const { choice } = pick;
  const selectedCardIds = useUiStore((s) => s.selectedCardIds);
  const selectedForChoice = selectedCardIds.filter((id) => choice.objectIds.includes(id));

  const canConfirm = canConfirmBoardChoice(choice, selectedForChoice, objects);
  const requiredPower =
    choice.selection.type === "totalPowerAtLeast" ||
    choice.selection.type === "totalPowerAtMost"
      ? choice.selection.power
      : null;
  const power =
    requiredPower != null
      ? boardChoiceSelectedPower(choice, selectedForChoice, objects)
      : null;

  return (
    <div className="space-y-2">
      <CountPickerControls count={pick.picked} max={pick.max} onChange={pick.commit} />
      <div className="text-center text-[11px] text-slate-300">
        {power == null
          ? t("boardChoice.groupCount", {
              selected: selectedForChoice.length,
              count: boardChoiceMaxSelection(choice) ?? pick.eligibleIds.length,
            })
          : t("boardChoice.groupPower", {
              selected: power,
              required: requiredPower,
            })}
      </div>
      <button
        type="button"
        className="w-full rounded bg-sky-700 px-2 py-1 font-bold text-white disabled:cursor-not-allowed disabled:bg-slate-800 disabled:text-white/50"
        disabled={!canConfirm}
        onClick={() => {
          dispatchAction(buildBoardChoiceAction(choice, selectedForChoice));
          onClose();
        }}
      >
        {t("boardChoice.confirm")}
      </button>
    </div>
  );
}

interface BlockTargetGroupControlsProps {
  pick: PilePickBy<"stacks">;
  objects: Record<ObjectId, GameObject> | undefined;
}

/**
 * One `role="group"` per {@link BlockTargetStack} (see the axis citations on
 * `utils/combat.ts::partitionBlockTargets`), each with a count stepper that
 * assigns the pending blocker to that many of the stack's members. Not
 * `ObjectChoiceList`: every member of a stack is interchangeable by
 * construction, so a #1..#N list would force a choice among indistinguishable
 * tokens the way `BoardChoiceGroupControls` already avoids for board choices.
 */
function BlockTargetGroupControls({ pick, objects }: BlockTargetGroupControlsProps) {
  const { t } = useTranslation("game");
  const { blockerId, stacks } = pick;
  const combatAttackers = useGameStore((s) => s.gameState?.combat?.attackers);

  // CR 702.22c: label bands by a stable 1-based ordinal over the distinct
  // band ids across every attacker in the current combat (ascending) — not
  // just this picker's own stacks — so a band keeps the same number across
  // different pending blockers and different piles instead of renumbering
  // per picker.
  const bandOrdinals = useMemo(() => {
    const distinctBandIds = Array.from(
      new Set(
        (combatAttackers ?? [])
          .map((attacker) => attacker.band_id ?? null)
          .filter((id): id is number => id !== null),
      ),
    ).sort((a, b) => a - b);
    return new Map(distinctBandIds.map((id, index) => [id, index + 1]));
  }, [combatAttackers]);

  const blockerName = objects?.[blockerId]?.name ?? t("attackTargetPicker.objectFallback", { id: blockerId });

  return (
    <div className="space-y-2">
      <div className="truncate text-center text-[11px] font-semibold text-slate-200">
        {t("permanent.blockingWith", { name: blockerName })}
      </div>
      {stacks.map((stack) => {
        const targetName =
          objects?.[stack.attackTarget.data]?.name
          ?? t("attackTargetPicker.objectFallback", { id: stack.attackTarget.data });
        // Every candidate comes from `valid_block_targets[pendingBlocker]`,
        // which `usePilePicker` only offers for the local player's own prompt —
        // so a Player target here is always this defender. No other-player name
        // fallback.
        const targetLabel =
          stack.attackTarget.type === "Player"
            ? t("attackTargetPicker.you")
            : stack.attackTarget.type === "Planeswalker"
              ? t("attackTargetPicker.planeswalkerTarget", { name: targetName })
              : t("attackTargetPicker.battleTarget", { name: targetName });

        const labelParts = [targetLabel];
        if (stack.bandId !== null) {
          labelParts.push(t("combat.bandBadge", { n: bandOrdinals.get(stack.bandId) }));
        }
        if (stack.mustBlock) labelParts.push(t("combat.mustBlockBadge"));
        if (stack.mustBeBlocked) labelParts.push(t("combat.mustBeBlockedBadge"));
        if (stack.minBlockers > 0) {
          labelParts.push(t("combat.blockNeedsBadge", { required: stack.minBlockers }));
        }
        if (stack.otherBlockerIds.length > 0) {
          labelParts.push(
            t("permanent.blockedBy", {
              names: stack.otherBlockerIds
                .map((id) => objects?.[id]?.name ?? t("attackTargetPicker.objectFallback", { id }))
                .join(", "),
            }),
          );
        }
        // Without a band, no direct selection means this attacker is
        // unblocked. A banded attacker may be blocked through a band-mate,
        // which this direct-selection picker deliberately does not derive.
        if (
          stack.bandId === null &&
          stack.assignedIds.length === 0 &&
          stack.otherBlockerIds.length === 0
        ) {
          labelParts.push(t("permanent.unblocked"));
        }
        const label = labelParts.join(" · ");

        return (
          <div key={stack.key} role="group" aria-label={label} className="space-y-1">
            <div className="truncate text-[10px] text-slate-300">{label}</div>
            <CountPickerControls count={stack.picked} max={stack.max} onChange={stack.commit} />
          </div>
        );
      })}
    </div>
  );
}

interface CountPickerControlsProps {
  count: number;
  max: number;
  onChange: (count: number) => void;
}

function CountPickerControls({ count, max, onChange }: CountPickerControlsProps) {
  const { t } = useTranslation("game");
  return (
    <div className="grid grid-cols-4 gap-1">
      <button
        type="button"
        className="rounded bg-slate-800 px-2 py-1 font-bold disabled:opacity-40"
        disabled={count <= 0}
        onClick={() => onChange(count - 1)}
      >
        -1
      </button>
      <button
        type="button"
        className="rounded bg-slate-800 px-2 py-1 font-bold disabled:opacity-40"
        disabled={count >= max}
        onClick={() => onChange(count + 1)}
      >
        +1
      </button>
      <button
        type="button"
        className="rounded bg-slate-800 px-2 py-1 font-bold disabled:opacity-40"
        disabled={count >= max}
        onClick={() => onChange(max)}
      >
        {t("permanent.pickAll")}
      </button>
      <button
        type="button"
        className="rounded bg-slate-800 px-2 py-1 font-bold disabled:opacity-40"
        disabled={count <= 0}
        onClick={() => onChange(0)}
      >
        {t("permanent.pickNone")}
      </button>
      <div className="col-span-4 text-center text-[11px] text-slate-300">
        {count} / {max}
      </div>
    </div>
  );
}

interface ObjectChoiceListProps {
  eligibleIds: ObjectId[];
  onChoose: (id: ObjectId) => void;
}

function ObjectChoiceList({ eligibleIds, onChoose }: ObjectChoiceListProps) {
  return (
    <div className="grid max-h-48 grid-cols-2 gap-1 overflow-auto">
      {eligibleIds.map((id, index) => (
        <button
          key={id}
          type="button"
          className="rounded bg-slate-800 px-2 py-1 font-semibold hover:bg-slate-700"
          onClick={() => onChoose(id)}
        >
          #{index + 1}
        </button>
      ))}
    </div>
  );
}
