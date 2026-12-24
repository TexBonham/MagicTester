import type { GameObject } from "../../adapter/types.ts";
import { useCardImage } from "../../hooks/useCardImage.ts";
import { objectImageProps } from "../../services/cardImageLookup.ts";
import { shouldRenderCardBack } from "../../viewmodel/cardProps.ts";
import { faceDownMarkerRef } from "../card/faceDownMarker.ts";

/** Which picture a card shows, as plain data: equal pictures have equal `key`s, whatever else changes on the card. */
export interface CardPicture {
  key: string;
  name: string;
  options: Omit<NonNullable<Parameters<typeof useCardImage>[1]>, "size">;
}

/** Lies face down and shows it: a permanent to everybody, any other card to those who may not look at it. */
export function liesFaceDown(card: GameObject): boolean {
  return shouldRenderCardBack(card) || (card.face_down && card.zone === "Battlefield");
}

/** The face of a face-down card, where the player may look at it. */
export function hiddenFaceOf(card: GameObject): GameObject["back_face"] {
  return card.face_down && !shouldRenderCardBack(card) ? card.back_face ?? null : null;
}

/** In the preview the player sees the face of a face-down card that they may look at. */
export function pictureOf(card: GameObject, look: "table" | "preview"): CardPicture | null {
  const face = look === "preview" ? hiddenFaceOf(card) : null;
  const picture = face ? pictureOfFace(face) : liesFaceDown(card) ? marker(card) : wholeCard(card);
  return picture && { ...picture, key: JSON.stringify(picture) };
}

/** The picture of a card of which only the name is known. */
export function pictureOfName(name: string): CardPicture {
  return { key: name, name, options: {} };
}

function wholeCard(card: GameObject): Omit<CardPicture, "key"> {
  const { cardName, faceIndex, oracleId, faceName, ownerPrinting, isToken, tokenFilters, tokenImageRef } = objectImageProps(card);
  return { name: cardName, options: { faceIndex, oracleId, faceName, ownerPrinting, isToken, tokenFilters, tokenImageRef } };
}

function pictureOfFace(face: NonNullable<GameObject["back_face"]>): Omit<CardPicture, "key"> {
  return { name: face.name, options: { oracleId: face.printed_ref?.oracle_id, faceName: face.printed_ref?.face_name } };
}

/** What lies on a face-down card to say why it is face down. Without one it has no picture. */
function marker(card: GameObject): Omit<CardPicture, "key"> | null {
  const tokenImageRef = faceDownMarkerRef(true, card.face_down_cause);
  return tokenImageRef && { name: "", options: { isToken: true, tokenImageRef } };
}

/** The picture's address, null while there is none. `strip` is only the painting, for a card in a row or in the hand. */
export function useCardPicture(picture: CardPicture | null, size: "strip" | "card") {
  const { ownerPrinting, ...options } = picture?.options ?? {};
  // A token's painting has no file of its own.
  const wanted = size === "card" || options.isToken ? "normal" : "art_crop";
  const { src, isLoading, advanceFailedSource } = useCardImage(picture?.name ?? "", { ...options, size: wanted, ownerPrinting });
  return {
    src: picture ? src : null,
    isLoading: picture !== null && isLoading,
    onError: () => { if (src) advanceFailedSource?.(src); },
  };
}
