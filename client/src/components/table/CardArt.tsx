import { memo } from "react";

import { useCardPicture, type CardPicture } from "./cardPicture.ts";

interface CardArtProps {
  picture: CardPicture | null;
  /** Shown while there is no picture. */
  ground: string;
  className: string;
}

/** The painting of a card, as a strip across the tile or the hand card. */
export const CardArt = memo(function CardArt({ picture, ground, className }: CardArtProps) {
  const { src, onError } = useCardPicture(picture, "strip");
  return (
    <span aria-hidden className={`block min-h-0 flex-1 overflow-hidden rounded-[3px] ${className}`} style={{ background: ground }}>
      {/* Faces are above the middle, on the painting as on a whole token card. */}
      {src && <img src={src} alt="" draggable={false} onError={onError} className="size-full object-cover object-[50%_30%]" />}
    </span>
  );
}, (before, after) => before.picture?.key === after.picture?.key && before.ground === after.ground && before.className === after.className);
