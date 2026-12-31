import type { PointerEvent } from "react";

import type { ObjectId } from "../../adapter/types.ts";
import { useClickPointerType } from "../../hooks/useClickPointerType.ts";
import type { useInspectHoverProps } from "../../hooks/useInspectHoverProps.ts";
import { useGameStore } from "../../stores/gameStore.ts";
import { useUiStore } from "../../stores/uiStore.ts";
import { isOpenlyNamed } from "../../viewmodel/cardProps.ts";
import { FOCUS_RING } from "./tableTheme.ts";

export type HoverProps = ReturnType<typeof useInspectHoverProps>;

interface CardNameButtonProps {
  id: ObjectId;
  name: string;
  /** Tells this place from others that name the same card. */
  surface: string;
  hoverProps: HoverProps;
}

/** A card's name, which shows the card in the preview while it is pointed at, and until later when it is pressed. */
export function CardNameButton({ id, name, surface, hoverProps }: CardNameButtonProps) {
  const { handlers, takePointerType } = useClickPointerType();
  // Of a card that has left the game, or is hidden or another one by now, only the name is known.
  const target = () => {
    const object = useGameStore.getState().gameState?.objects[id];
    return object && isOpenlyNamed(object, name) ? id : name;
  };
  return (
    <button
      type="button"
      {...hoverProps(name, surface)}
      {...handlers}
      onPointerEnter={(event: PointerEvent) => hoverProps(target(), surface).onPointerEnter(event)}
      onClick={(event) => useUiStore.getState().inspectObjectSticky(target(), name, "cursor", name, undefined, undefined, takePointerType(event))}
      className={`cursor-pointer rounded-sm text-left font-semibold text-table-ink hover:underline ${FOCUS_RING}`}
    >
      {name}
    </button>
  );
}
