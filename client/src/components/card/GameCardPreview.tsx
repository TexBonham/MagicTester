import { useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";

import { usePreviewDismiss } from "../../hooks/usePreviewDismiss.ts";
import { useGameStore } from "../../stores/gameStore.ts";
import { usePreferencesStore } from "../../stores/preferencesStore.ts";
import { useUiStore } from "../../stores/uiStore.ts";
import { isOpenlyNamed, namedOtherFace } from "../../viewmodel/cardProps.ts";
import { CardPreview } from "./CardPreview.tsx";
import { previewNames } from "./previewNames.ts";

/**
 * In-game wrapper around <CardPreview> that owns the hover-frequency uiStore
 * subscriptions (inspectedObjectId / inspectedFaceName / isDragging / shiftHeld)
 * and resolves the inspected object's display names from game state.
 *
 * Isolating these subscriptions in a leaf keeps GamePageContent from
 * re-rendering — and cascading into the entire battlefield + Framer Motion
 * layout machinery — on every card hover. The deck-builder/draft call sites
 * pass `cardName` to <CardPreview> directly; only the in-game preview derives
 * it from the inspected game object, which is what this component does.
 */
export function GameCardPreview() {
  const { t } = useTranslation("game");
  // Lives here (not in GamePageContent) so its inspectedObjectId/previewSticky
  // subscriptions don't re-render the whole page on every hover. This component
  // is always mounted, so the dismiss listeners run for the game's full life.
  usePreviewDismiss();

  const inspectedObjectId = useUiStore((s) => s.inspectedObjectId);
  const inspectedCardName = useUiStore((s) => s.inspectedCardName);
  const backCatalogName = useGameStore((s) => inspectedCardName == null
    ? undefined
    : s.gameState?.derived?.public_pile_back_catalog_names?.[inspectedCardName]);
  const inspectedFaceName = useUiStore((s) => s.inspectedFaceName);
  const previewPlacement = useUiStore((s) => s.previewPlacement);
  const isDragging = useUiStore((s) =>
    s.isDragging || s.cardCarrySettleOwners.size > 0 || s.mobileHandGesture?.phase === "return",
  );
  const isReturningRefusal = useUiStore((s) => s.cardReturnPreviewOwners.size > 0);
  const shiftHeld = useUiStore((s) => s.shiftHeld);
  const previewSticky = useUiStore((s) => s.previewSticky);
  const touchInspection = useUiStore((s) => s.previewInput === "touch");
  const altHeld = useUiStore((s) => s.altHeld);
  // A replaced game reuses object ids, so an open inspection would carry over to
  // whatever now has the id. Close it; looking again is a new inspection. A live
  // touch gesture is left alone: its release is decided by the hand, and closing
  // here would hide the lifted card while the finger can still play it.
  const sessionGeneration = useGameStore((s) => s.gameSessionGeneration);
  const touchGestureLive = useUiStore((s) => s.mobileHandGesture != null);
  const dismissPreview = useUiStore((s) => s.dismissPreview);
  // The game an inspection began in. Taken while rendering, not in an effect, so
  // the first render of a replaced game already knows the open inspection is
  // from the old one; otherwise it would draw the new game's card for as long as
  // the closing zoom stays on screen.
  const inspectionTarget = inspectedObjectId ?? inspectedCardName;
  const inspectionRef = useRef({ target: inspectionTarget, generation: sessionGeneration });
  if (inspectionRef.current.target !== inspectionTarget) {
    inspectionRef.current = { target: inspectionTarget, generation: sessionGeneration };
  }
  const inspectionReplaced = inspectionRef.current.generation !== sessionGeneration && !touchGestureLive;
  // Every replacement also clears the store, which cancels a hover still waiting
  // out its delay, whether or not anything was open.
  const lastGenerationRef = useRef(sessionGeneration);
  useEffect(() => {
    if (lastGenerationRef.current === sessionGeneration) return;
    lastGenerationRef.current = sessionGeneration;
    if (useUiStore.getState().mobileHandGesture == null) dismissPreview();
  }, [sessionGeneration, dismissPreview]);
  const previewSource = useUiStore((s) => s.previewSource);
  // Card-preview behavior preference. In "shift" mode the preview only renders
  // while Shift is held; in "side" mode it docks to the screen edge.
  const cardPreviewMode = usePreferencesStore((s) => s.cardPreviewMode);
  // An inspection opened by a name (the game log) follows its object only while that is openly this card: the card can go into a
  // library or come back face down while the preview is up.
  const obj = useGameStore((s) => {
    const object = inspectedObjectId != null ? s.gameState?.objects[inspectedObjectId] : undefined;
    return object && (inspectedCardName == null || isOpenlyNamed(object, inspectedCardName)) ? object : null;
  });

  const promptCardName = useGameStore((s) =>
    inspectedObjectId != null
      ? s.gameState?.derived?.graveyard_arrangement_names?.[inspectedObjectId]
      : undefined,
  );

  // Suppress the preview while a card is being dragged — the drag ghost is the
  // visual feedback, and the inspected object would otherwise flash behind it.
  const arrangementName = !isDragging && !inspectionReplaced ? promptCardName : undefined;
  // An arrival's printed name is available through the prompt. Its live
  // library object still carries masked display data.
  const inspectedObj = !isDragging && !inspectionReplaced && arrangementName === undefined ? obj : null;

  const { cardName: resolvedCardName, otherFaceName: inspectedOtherFaceName } = inspectedObj
    ? previewNames(inspectedObj, t("card.faceDownName"))
    : { cardName: inspectedCardName, otherFaceName: null };

  // A sticky preview is an explicit request (long-press or a log card link),
  // so it must remain visible even when the hover-only Shift mode is selected.
  const previewSuppressed =
    isDragging || isReturningRefusal || inspectionReplaced
    || (cardPreviewMode === "shift" && !shiftHeld && !previewSticky);

  return (
    <CardPreview
      cardName={previewSuppressed ? null : arrangementName ?? resolvedCardName}
      // The same preview stays up when its object is no longer openly the named card; it then shows the card by its name.
      objectId={inspectedObj?.id ?? (inspectedCardName != null ? inspectedObjectId : null)}
      openedAs={inspectedCardName}
      objectGeneration={touchGestureLive ? sessionGeneration : inspectionRef.current.generation}
      backCatalogName={backCatalogName}
      backFaceName={previewSuppressed ? null : inspectedOtherFaceName}
      showsOtherFace={inspectedObj != null && namedOtherFace(inspectedObj, inspectedFaceName) != null}
      touchInspection={touchInspection}
      dockSide={cardPreviewMode === "side" || previewPlacement === "side"}
      fromDialog={previewPlacement === "side"}
      mobileLayout={
        !previewSticky && !altHeld && (previewSource === "pointerHover" || previewSource === "playerHand" || inspectedCardName != null)
          ? "hover"
          : "modal"
      }
      handSourceObjectId={
        inspectedObj?.zone === "Hand" && previewSource === "playerHand" ? inspectedObj.id : null
      }
    />
  );
}
