import { memo, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { useTranslation } from "react-i18next";

import type { GameObject, ObjectId } from "../../adapter/types.ts";
import { useDisplayStack, type DisplayStackEntry } from "../../game/decision/useDisplayStack.ts";
import { useCardNameLocalizer } from "../../hooks/useCardNameLocalizer.ts";
import { useEngineCardData } from "../../hooks/useEngineCardData.ts";
import { usePerspectivePlayerId } from "../../hooks/usePlayerId.ts";
import { usePreviewDismiss } from "../../hooks/usePreviewDismiss.ts";
import { useGameStore } from "../../stores/gameStore.ts";
import { usePreferencesStore } from "../../stores/preferencesStore.ts";
import { useUiStore } from "../../stores/uiStore.ts";
import { hoveredCard } from "../../utils/cardHoverProbe.ts";
import { formatTypeLine, isOpenlyNamed, namedOtherFace } from "../../viewmodel/cardProps.ts";
import { emblemText } from "../../viewmodel/emblems.ts";
import { CardPreview } from "../card/CardPreview.tsx";
import { previewNames } from "../card/previewNames.ts";
import { RichLabel } from "../mana/RichLabel.tsx";
import { hiddenFaceOf, liesFaceDown, pictureOf, pictureOfName, useCardPicture } from "./cardPicture.ts";
import type { TableDensity } from "./tableDensity.ts";
import { usePointedFact } from "./pointedFact.ts";
import { tileColors } from "./tableTheme.ts";
import { numbersOf } from "./tileState.ts";
import { useTileWords } from "./tileWords.ts";
import { useCardFacts, useStackFacts } from "./useCardFacts.ts";

export interface TablePreviewProps {
  density: TableDensity;
}

const HEIGHT: Record<TableDensity, number> = { full: 306, low: 244, plain: 244 };
const PADDING = 11;
/** A card's width to its height, as its picture has it. */
const CARD_SHAPE = 203 / 284;
/** The pointer may cross the gap to the next card, or go on to the preview, before that shows something else. */
const LINGER_MS = 400;

/**
 * The card that the player points at, always in the same place. While that is none, what resolves next, and without that
 * the commander. The only part of the view that listens to the pointer.
 */
export const TablePreview = memo(function TablePreview({ density }: TablePreviewProps) {
  const { t } = useTranslation("game");
  usePreviewDismiss();
  useNewGameForgets();
  const box = useRef<HTMLElement>(null);
  const pointedAt = usePointedAt();
  const { card, name, ability } = useSubject(useLingering(pointedAt, LINGER_MS));
  // A card that is pointed at while the keyboard's focus is on a fact comes first.
  const fact = usePointedFact((s) => (pointedAt === null ? s.fact : null));
  const facts = useCardFacts(card);
  const ofAbility = useStackFacts(ability);
  const lines = ability ? ofAbility : facts;
  const numbers = card ? numbersOf(card) : "";

  const height = HEIGHT[density] - 2 * PADDING;
  const subject = card?.id ?? name;
  const [entered, setEntered] = useState(false);
  return (
    <section
      ref={box}
      aria-label={t("solo.table.sections.preview")}
      data-card-hover
      onPointerEnter={(event) => {
        if (event.pointerType === "touch" || subject === null || fact) return;
        setEntered(true);
        useUiStore.getState().inspectObject(subject);
      }}
      onPointerLeave={() => {
        setEntered(false);
        if (subject !== null) useUiStore.getState().leaveInspect(subject);
      }}
      className="flex flex-none gap-3 rounded-md bg-table-panel"
      style={{ height: HEIGHT[density], padding: PADDING }}
    >
      {fact ? (
        <div className="thin-scrollbar flex min-w-0 flex-1 flex-col gap-2 overflow-y-auto [overflow-wrap:anywhere]">
          <h2 className="text-base/[1.3] font-semibold">{fact.text}</h2>
          <p className="whitespace-pre-line text-table-soft"><RichLabel text={fact.why ?? ""} size="xs" /></p>
        </div>
      ) : subject === null ? <p className="m-auto text-center text-table-quiet">{t("solo.table.facts.nothing")}</p> : (
        <>
          <div className="flex-none" style={{ width: Math.round(height * CARD_SHAPE), height }}>
            <WholeCard card={card} name={name} density={density} />
          </div>
          <div className="thin-scrollbar flex min-w-0 flex-1 flex-col gap-1.5 overflow-y-auto">
            {numbers && <strong className="text-[25px]/none font-semibold tabular-nums">{numbers}</strong>}
            {lines.length > 0 && (
              <ul className="flex flex-col gap-1 text-[13px]/[1.35] text-table-soft [overflow-wrap:anywhere]">
                {lines.map((line, at) => <li key={at}><RichLabel text={line} size="xs" /></li>)}
              </ul>
            )}
          </div>
        </>
      )}
      <LargeCard card={card} name={name} beside={box} entered={entered && subject !== null} pointedAt={pointedAt} />
    </section>
  );
});

interface Subject {
  card: GameObject | null;
  /** Of a card that is known by its name alone: from the log, or the source of an ability that is gone. */
  name: string | null;
  /** The ability of that card that resolves next: what it does is said beside the card. */
  ability: DisplayStackEntry | undefined;
}

/** What the preview shows: the card pointed at, else what resolves next, else the commander. */
function useSubject(pointedAt: ObjectId | string | null): Subject {
  const top = useDisplayStack().at(0);
  const viewer = usePerspectivePlayerId();
  const objects = useGameStore((s) => s.gameState?.objects);
  return useMemo(() => {
    const found = typeof pointedAt === "number" ? objects?.[pointedAt] : undefined;
    if (found) return { card: found, name: null, ability: undefined };
    if (typeof pointedAt === "string") return { card: null, name: pointedAt, ability: undefined };
    if (top) {
      const card = objects?.[top.sourceId] ?? null;
      return { card, name: card ? null : top.name, ability: top.kind.type === "Ability" ? top : undefined };
    }
    const commander = Object.values(objects ?? {}).find((object) => object.is_commander && object.owner === viewer);
    return { card: commander ?? null, name: null, ability: undefined };
  }, [objects, pointedAt, top, viewer]);
}

/** The card under the pointer or the keyboard's focus: an object of the game, or a name where only that is known. One that
 *  was opened by its name (from the log) stays the object only while that is openly this card: it can go into a library or
 *  come back face down meanwhile. */
function usePointedAt(): ObjectId | string | null {
  const id = useUiStore((s) => s.inspectedObjectId);
  const name = useUiStore((s) => s.inspectedCardName);
  const isObject = useGameStore((s) => {
    if (id === null || name === null) return id !== null;
    const object = s.gameState?.objects[id];
    return object !== undefined && isOpenlyNamed(object, name);
  });
  return isObject ? id : name;
}

function useLingering<T>(value: T | null, ms: number): T | null {
  const [kept, setKept] = useState(value);
  useEffect(() => {
    if (value !== null) {
      setKept(value);
      return undefined;
    }
    const timer = setTimeout(() => setKept(null), ms);
    return () => clearTimeout(timer);
  }, [ms, value]);
  return value ?? kept;
}

/** Another game in this one's place uses the same ids for other cards. */
function useNewGameForgets(): void {
  const generation = useGameStore((s) => s.gameSessionGeneration);
  const known = useRef(generation);
  useLayoutEffect(() => {
    if (known.current === generation) return;
    known.current = generation;
    useUiStore.getState().dismissPreview();
  }, [generation]);
}

/** The card's picture. Until it is there, or when there is none, the card as text: name, kind and rules. */
function WholeCard({ card, name, density }: { card: GameObject | null; name: string | null; density: TableDensity }) {
  const { nameOf } = useTileWords();
  const localizedName = useCardNameLocalizer();
  const { src, onError } = useCardPicture(card ? pictureOf(card, "preview") : pictureOfName(name ?? ""), "card");
  const face = card && hiddenFaceOf(card);
  const shownName = face ? localizedName(face.name) : card ? nameOf(card) : name ?? "";
  if (src) return <img src={src} alt={shownName} draggable={false} onError={onError} className="size-full rounded-[11px] object-cover" />;
  return <WrittenCard card={card} name={shownName} density={density} />;
}

function WrittenCard({ card, name, density }: { card: GameObject | null; name: string; density: TableDensity }) {
  const face = card && hiddenFaceOf(card);
  // What lies face down for this player stays unknown: not even its text is looked up.
  const text = useEngineCardData(face ? face.name : card ? (liesFaceDown(card) ? null : card.name) : name);
  const { paper, art, ink } = card ? tileColors({ ...card, tapped: false }) : NO_COLORS;
  const { card_types: types, keywords } = face ?? card ?? {};
  const rules = card?.is_emblem ? emblemText(card) : card?.token_rules_text ?? text?.oracle_text;
  return (
    <div
      className={`flex size-full flex-col rounded-[11px] font-table-card font-semibold ${density === "full" ? "gap-2 p-2.5" : "gap-1.5 p-2"}`}
      style={{ background: paper, color: ink }}
    >
      <h2 className="flex-none text-base/[18px] [overflow-wrap:anywhere]">{name}</h2>
      <span aria-hidden className={`flex-none rounded ${density === "full" ? "h-[118px]" : "h-[68px]"}`} style={{ background: art }} />
      {types && <span className="line-clamp-2 flex-none text-sm/[1.35]">{text?.localized_type_line ?? formatTypeLine(types, keywords)}</span>}
      <div className="thin-scrollbar min-h-0 flex-1 overflow-y-auto whitespace-pre-line rounded bg-white/12 p-2 text-[13px]/[1.3] font-medium">
        {rules && <RichLabel text={rules} size="xs" />}
      </div>
    </div>
  );
}
const NO_COLORS = { paper: "#343b44", art: "#5d6975", ink: "#f4f6f8" };

interface LargeCardProps {
  card: GameObject | null;
  name: string | null;
  beside: React.RefObject<HTMLElement | null>;
  /** The pointer is on the preview. */
  entered: boolean;
  pointedAt: ObjectId | string | null;
}

/** The classic board's preview: large, with the rulings and what the engine reads in the card on Alt. */
function LargeCard({ card, name, beside, entered, pointedAt }: LargeCardProps) {
  const { t } = useTranslation("game");
  const altHeld = useUiStore((s) => s.altHeld);
  const faceName = useUiStore((s) => s.inspectedFaceName);
  const dockSide = usePreferencesStore((s) => s.cardPreviewMode === "side");
  const waitsForShift = useUiStore((s) => !s.shiftHeld && !s.previewSticky);
  const onShift = usePreferencesStore((s) => s.cardPreviewMode === "shift");
  const inWindow = useMemo(() => pointedAt !== null && isInWindow(hoveredCard()), [pointedAt]);
  const names = card ? previewNames(card, t("card.faceDownName")) : { cardName: name, otherFaceName: null };

  const shown = entered || (pointedAt !== null && (altHeld || (inWindow && !(onShift && waitsForShift))));
  const place = shown && !inWindow ? beside.current?.getBoundingClientRect() : undefined;
  return createPortal(
    <CardPreview
      cardName={shown ? names.cardName : null}
      objectId={card?.id ?? null}
      backFaceName={names.otherFaceName}
      showsOtherFace={card !== null && namedOtherFace(card, faceName) !== null}
      position={place && { x: place.left, y: place.top + place.height / 2 }}
      dockSide={inWindow && dockSide}
      mobileLayout="hover"
    />,
    document.body,
  );
}

/** A window over the table (a zone, the opening hand) covers the preview, so its cards are shown beside the pointer. */
function isInWindow(card: Element | null): boolean {
  return card !== null && card.closest("[data-testid='table-view']") === null;
}
