import { memo, useCallback, useId, useLayoutEffect, useMemo, useState, type MouseEvent } from "react";
import { useTranslation } from "react-i18next";
import { useShallow } from "zustand/react/shallow";

import type { AttackTarget, PlayerId } from "../../adapter/types.ts";
import { attackTotals, type AttackTotals } from "../../game/decision/attackTotals.ts";
import { useDisplayStack } from "../../game/decision/useDisplayStack.ts";
import { splitPiles } from "../../game/board/combatPiles.ts";
import { usePlayerTarget } from "../../game/board/usePlayerTarget.ts";
import { useCardNameLocalizer } from "../../hooks/useCardNameLocalizer.ts";
import { formatLifeReadout, lifeReadout } from "../../hooks/useDisplayedLife.ts";
import { usePerspectivePlayerId } from "../../hooks/usePlayerId.ts";
import { useGameStore } from "../../stores/gameStore.ts";
import { usePreferencesStore } from "../../stores/preferencesStore.ts";
import { useUiStore } from "../../stores/uiStore.ts";
import { attackTargetKey } from "../../utils/combat.ts";
import { getAllOpponentIds, getPlayerZoneIds } from "../../viewmodel/gameStateView.ts";
import { useAttackAim, useAttackTargets } from "./attackAim.ts";
import { CardTile } from "./CardTile.tsx";
import { useChoosableIds } from "./choosable.ts";
import { boardSummary, opponentPiles } from "./opponentBoard.ts";
import { usePlayerFacts } from "./playerFacts.ts";
import { useSeatNames } from "./seatNames.ts";
import { useTableMarks } from "./tableMarks.ts";
import { EDGE, FOCUS_RING } from "./tableTheme.ts";
import { pileKeys, useSplitPiles } from "./useSplitPiles.ts";
import { ZONES, ZoneButton, type ViewZone } from "./ZoneButton.tsx";

/** The three zone buttons of an open row stand where this many cards would. */
const ZONES_TAKE_TILES = 2;

const playerTarget = (playerId: PlayerId): AttackTarget => ({ type: "Player", data: playerId });

interface OpponentLinesProps {
  onViewZone: ViewZone;
  /** Told how many places for cards each open row takes, whenever that changes. */
  onOpenPiles: (places: readonly number[]) => void;
}

/** One line for each opponent, and under it the opponent's permanents while they are open. */
export const OpponentLines = memo(function OpponentLines({ onViewZone, onOpenPiles }: OpponentLinesProps) {
  const { t } = useTranslation("game");
  const viewer = usePerspectivePlayerId();
  const opponents = useGameStore(useShallow((s) => getAllOpponentIds(s.gameState, viewer)));
  const damage = useDeclaredDamage();
  const openRows = useOpenRows(opponents);

  const places = openRows.places.join();
  useLayoutEffect(() => onOpenPiles(places === "" ? [] : places.split(",").map(Number)), [onOpenPiles, places]);

  return (
    <section aria-label={t("solo.opponents")} className="flex flex-none flex-col gap-(--table-line-gap)">
      {opponents.map((id) => (
        <OpponentLine
          key={id}
          playerId={id}
          open={openRows.isOpen(id)}
          onToggle={openRows.staysOpen(id) ? undefined : openRows.toggle}
          coming={damage.get(attackTargetKey(playerTarget(id)))}
          onViewZone={onViewZone}
        />
      ))}
    </section>
  );
});

/** What the creatures that are picked to attack would deal, by target, while the attack is being declared. */
function useDeclaredDamage(): ReadonlyMap<string, AttackTotals> {
  const declaring = useAttackTargets().length > 0;
  const selected = useUiStore((s) => s.selectedAttackers);
  const targets = useUiStore((s) => s.attackTargetAssignments);
  const previews = useGameStore((s) => s.gameState?.derived?.unblocked_attack_previews);
  return useMemo(
    () => (declaring ? attackTotals(selected, targets, previews) : new Map()),
    [declaring, previews, selected, targets],
  );
}

/** Which opponents' rows are open: those that the player opened, and those that hold a card to choose. */
function useOpenRows(opponents: readonly PlayerId[]) {
  const [opened, setOpened] = useState<ReadonlySet<PlayerId>>(new Set());
  const gameState = useGameStore((s) => s.gameState);
  const showOwnerPrintings = usePreferencesStore((s) => s.showOwnerPrintings);
  const choosable = useChoosableIds();
  const { partOf } = useTableMarks();

  const offering = useMemo(() => {
    if (!gameState || choosable.size === 0) return new Set<PlayerId>();
    const onBattlefield = new Set(gameState.battlefield);
    return new Set(opponents.filter((seat) =>
      [...choosable].some((id) => onBattlefield.has(id) && gameState.objects[id]?.controller === seat)
      || ZONES.some((zone) => getPlayerZoneIds(gameState, zone, seat).some((id) => choosable.has(id)))));
  }, [choosable, gameState, opponents]);

  const staysOpen = (seat: PlayerId) => offering.has(seat);
  const isOpen = (seat: PlayerId) => opened.has(seat) || staysOpen(seat);
  const toggle = useCallback((seat: PlayerId) => setOpened((before) => {
    const after = new Set(before);
    if (!after.delete(seat)) after.add(seat);
    return after;
  }), []);
  const places = opponents.filter(isOpen)
    .map((seat) => splitPiles(opponentPiles(gameState, seat, showOwnerPrintings), partOf).length + ZONES_TAKE_TILES);
  return { isOpen, staysOpen, toggle, places };
}

interface OpponentLineProps {
  playerId: PlayerId;
  open: boolean;
  /** Undefined while the row holds a card to choose: it stays open for that. */
  onToggle: ((playerId: PlayerId) => void) | undefined;
  /** What the attack that is being declared sends here. */
  coming: AttackTotals | undefined;
  onViewZone: ViewZone;
}

const OpponentLine = memo(function OpponentLine({ playerId, open, onToggle, coming, onViewZone }: OpponentLineProps) {
  const { t } = useTranslation("game");
  const rowId = useId();
  const name = useSeatNames()(playerId);
  const gameState = useGameStore((s) => s.gameState);
  const target = usePlayerTarget(playerId);
  const attack = useAttackChoice(playerId);
  const notes = useNotes(playerId, { offered: target !== null, aimedAt: attack?.aimedAt ?? false, coming });
  const facts = usePlayerFacts(playerId);
  const permanents = usePermanentsText(playerId);
  const [lands, others] = permanents;

  const player = gameState?.players[playerId];
  const life = formatLifeReadout(lifeReadout(gameState, playerId));
  const hand = t("solo.table.cardsInHand", { count: player?.hand.length ?? 0 });
  const out = player?.is_eliminated === true || gameState?.eliminated_players?.includes(playerId) === true;

  if (out) {
    const eliminated = t("player.eliminated");
    return (
      <Seat playerId={playerId}>
        <button type="button" disabled aria-label={`${name}, ${eliminated}`} className={`${LINE} border-table-hairline bg-table-panel text-table-quiet`}>
          <span className={NAME}>{name}</span>
          <span>{eliminated}</span>
        </button>
      </Seat>
    );
  }

  // One click, one meaning: the choice that is open comes first, then the attack, then a look at the permanents.
  const click = (event: MouseEvent) => {
    // The second click of a double click would choose the same player for the next target.
    if (target && event.detail > 1) return;
    if (target) target.choose();
    else if (attack) attack.aim();
    else onToggle?.(playerId);
  };
  const nothingToDo = !target && !attack && !onToggle;
  const edge = notes.at(0)?.edge;
  return (
    <Seat playerId={playerId}>
      <button
        type="button"
        onClick={click}
        aria-label={[name, `${life} ${t("solo.table.life")}`, hand, ...facts, permanents.join(" "), ...notes.map(({ text }) => text)].join(", ")}
        aria-disabled={nothingToDo || undefined}
        aria-expanded={target || attack ? undefined : open}
        aria-controls={target || attack || !open ? undefined : rowId}
        aria-pressed={!target && attack ? attack.aimedAt : undefined}
        style={edge ? { borderColor: EDGE[edge] } : undefined}
        className={`${LINE} ${FOCUS_RING} ${nothingToDo ? "cursor-default" : "cursor-pointer"} border-table-hairline ${edge === "aimed" ? "bg-table-aimed-ground" : "bg-table-panel"}`}
      >
        <span className={NAME}>{name}</span>
        <span className="flex min-w-[74px] items-baseline gap-1.5">
          <strong data-life-total={playerId} className="text-xl/[1.35] font-semibold tabular-nums">{life}</strong>
          <span className="text-[13px] text-table-quiet">{t("solo.table.life")}</span>
        </span>
        <span className="min-w-[62px] text-table-soft">{hand}</span>
        {facts.map((fact) => <span key={fact} className="font-semibold">{fact}</span>)}
        <span title={permanents.join(" ")} className="flex min-w-0 flex-1 text-table-soft">
          <span className="truncate">{lands}</span>
          {others !== undefined && <span className="flex-none whitespace-pre">{` ${others}`}</span>}
        </span>
        {notes.map((note) => (
          <span key={note.text} className="font-semibold" style={{ color: EDGE[note.edge] }}>{note.text}</span>
        ))}
      </button>
      {open && <OpponentRow id={rowId} playerId={playerId} name={name} onViewZone={onViewZone} />}
    </Seat>
  );
});

const LINE = "flex h-(--table-line) w-full items-center gap-5 whitespace-nowrap rounded-md border px-3 text-left";
const NAME = "min-w-24 font-semibold";

/** The hooks by which the page's other layers find a player. */
function Seat({ playerId, children }: { playerId: PlayerId; children: React.ReactNode }) {
  return (
    <div data-player-hud={playerId} data-testid={`player-area-${playerId}`} className="flex flex-col gap-(--table-line-gap)">
      {children}
    </div>
  );
}

/** What the line does for the attack that is being declared, or null while this opponent can't be attacked. */
function useAttackChoice(playerId: PlayerId): { aimedAt: boolean; aim: () => void } | null {
  const targets = useAttackTargets();
  const aimed = useAttackAim();
  const setAttackAim = useUiStore((s) => s.setAttackAim);
  const target = targets.find((candidate) => candidate.type === "Player" && candidate.data === playerId);
  if (!target) return null;
  return {
    aimedAt: aimed !== null && attackTargetKey(aimed) === attackTargetKey(target),
    aim: () => setAttackAim(target),
  };
}

interface Note {
  text: string;
  edge: "aimed" | "attacking";
}

/** What is happening to this opponent, for the end of the line. */
function useNotes(
  playerId: PlayerId,
  { offered, aimedAt, coming }: { offered: boolean; aimedAt: boolean; coming: AttackTotals | undefined },
): Note[] {
  const { t } = useTranslation("game");
  const top = useDisplayStack().at(0);
  const attackers = useGameStore((s) => Object.values(s.gameState?.derived?.attack_targets ?? {})
    .filter((target) => target.type === "Player" && target.data === playerId).length);

  if (offered) return [{ text: t("solo.table.canBeChosen"), edge: "aimed" }];
  if (top?.kind.type === "Spell" && top.controller.id === playerId) {
    return [{ text: t("solo.table.casts", { card: top.name }), edge: "aimed" }];
  }
  const notes: Note[] = [];
  if (aimedAt) notes.push({ text: t("solo.table.attackersGoHere"), edge: "attacking" });
  if (coming) notes.push({ text: t("solo.table.damageComing", { count: coming.damage }), edge: "attacking" });
  else if (attackers > 0) notes.push({ text: t("solo.table.attackersComing", { count: attackers }), edge: "attacking" });
  return notes;
}

/** "8 lands: Plains ×5, Island ×3" and, when there are any, "+ 2 others". */
function usePermanentsText(playerId: PlayerId): [lands: string, others?: string] {
  const { t } = useTranslation("game");
  const localizedName = useCardNameLocalizer();
  const gameState = useGameStore((s) => s.gameState);
  return useMemo(() => {
    const { lands, landNames, others } = boardSummary(gameState, playerId);
    const names = landNames.map(({ name, count }) =>
      count === 1 ? localizedName(name) : t("solo.table.pile", { name: localizedName(name), count }));
    const text = lands === 0
      ? t("solo.table.noLands")
      : t("solo.table.landsNamed", { lands: t("solo.table.lands", { count: lands }), names: names.join(", ") });
    return others === 0 ? [text] : [text, t("solo.table.others", { count: others })];
  }, [gameState, localizedName, playerId, t]);
}

interface OpponentRowProps {
  id: string;
  playerId: PlayerId;
  name: string;
  onViewZone: ViewZone;
}

function OpponentRow({ id, playerId, name, onViewZone }: OpponentRowProps) {
  const { t } = useTranslation("game");
  const gameState = useGameStore((s) => s.gameState);
  const showOwnerPrintings = usePreferencesStore((s) => s.showOwnerPrintings);
  const { split, asking } = useSplitPiles();
  const piles = useMemo(
    () => split(opponentPiles(gameState, playerId, showOwnerPrintings)),
    [gameState, playerId, showOwnerPrintings, split],
  );
  const keys = pileKeys(piles);
  const cards = piles.reduce((sum, pile) => sum + pile.count, 0);
  return (
    <div
      id={id}
      role="group"
      aria-label={`${name}: ${t("solo.table.permanents")}`}
      className="flex gap-2 rounded-md bg-table-row py-(--table-row-pad) pr-2"
    >
      <div className="w-[104px] flex-none pl-3 pt-1">
        <div className="font-semibold leading-[1.2]">{t("solo.table.permanents")}</div>
        <div className="mt-1 text-[13px] text-table-quiet">
          {cards === 0 ? t("solo.table.noPermanents") : t("solo.table.permanentCount", { count: cards })}
        </div>
      </div>
      <div className="flex min-w-0 flex-1 flex-wrap gap-(--table-tile-gap)">
        {piles.map((pile, index) => <CardTile key={keys[index]} pile={pile} asking={asking} />)}
        <div className="flex flex-none gap-1.5">
          {ZONES.map((zone) => (
            <ZoneButton
              key={zone}
              zone={zone}
              playerId={playerId}
              onViewZone={onViewZone}
              className="h-(--table-tile) w-[84px] border border-table-outline px-1 text-center text-[13px]/tight [overflow-wrap:anywhere]"
            />
          ))}
        </div>
      </div>
    </div>
  );
}
