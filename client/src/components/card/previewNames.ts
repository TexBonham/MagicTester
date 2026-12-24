import type { GameObject } from "../../adapter/types.ts";
import { cardImageLookup } from "../../services/cardImageLookup.ts";
import { shouldRenderCardBack } from "../../viewmodel/cardProps.ts";
import { faceDownMarkerName } from "./faceDownMarker.ts";

export interface PreviewNames {
  /** What `CardPreview` shows for the object; null when there is nothing that this player may see. */
  cardName: string | null;
  /** The "other" face: when viewing front, this is back_face; when viewing back, this is the front. */
  otherFaceName: string | null;
}

/** The names under which the preview looks an object up, by what the player may know about it. */
export function previewNames(obj: GameObject, faceIndex: number, faceDownName: string): PreviewNames {
  if (shouldRenderCardBack(obj)) {
    // An OPPONENT's face-down permanent previews as its cause MARKER (full
    // size, reminder text included) — the identity stays hidden; the image
    // itself resolves inside `CardPreview` from the object's cause (#7547).
    // With no marker printing (unknown cause from an older save, or the
    // Ixidron class — an effect turned it face down, CR 708.2a) the hover
    // still answers: the generic label routes `CardPreview` onto the plain
    // card back, which reveals nothing. BATTLEFIELD only — a face-down card
    // in a hidden zone (hideaway exile, issue #2889) keeps rendering no
    // preview at all: it has no public characteristics the back could stand
    // in for, and that row pins exactly this.
    return {
      cardName: faceDownMarkerName(true, obj.face_down_cause) ?? (obj.zone === "Battlefield" ? faceDownName : null),
      otherFaceName: null,
    };
  }
  // A face-down permanent the viewer may look at (their own morph/manifest —
  // CR 708.5): the live face is blanked per CR 708.2a, so the PREVIEW is the
  // peek — it always shows the stored real face, no matter which face index
  // the hover carries (#7547). The battlefield tile keeps the cause marker.
  // It has no OTHER printed face: its `back_face` is the stored real face.
  if (obj.face_down && obj.back_face) return { cardName: obj.back_face.name, otherFaceName: null };
  // Scryfall lookups must use the front-face name (scryfall-data.json indexes
  // only front faces). When a permanent has transformed, the engine swaps
  // obj.name to the back-face name — cardImageLookup recovers the front name
  // from obj.back_face. See services/cardImageLookup.ts (issue #90).
  if (!obj.back_face) return { cardName: cardImageLookup(obj).name, otherFaceName: null };
  return faceIndex === 1
    ? { cardName: obj.back_face.name, otherFaceName: obj.name }
    : { cardName: cardImageLookup(obj).name, otherFaceName: obj.back_face.name };
}
