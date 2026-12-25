import { createContext, useContext, useMemo } from "react";
import { useTranslation } from "react-i18next";

import type { AttackTarget, GameObject, ObjectId } from "../../adapter/types.ts";
import { useAttackAssignments } from "../../game/board/combatPiles.ts";
import { useBlockDraft } from "../../game/choiceDraft.ts";
import { usePerspectivePlayerId } from "../../hooks/usePlayerId.ts";
import { useGameStore } from "../../stores/gameStore.ts";
import { useUiStore } from "../../stores/uiStore.ts";
import { attackTargetKey, blockersByAttacker } from "../../utils/combat.ts";
import { useBoardInteractionState } from "../board/BoardInteractionContext.tsx";
import { useAttackAim } from "./attackAim.ts";
import { useTileWords } from "./tileWords.ts";
import type { EDGE } from "./tableTheme.ts";
import type { CombatStanding } from "./tileState.ts";

/** What a card has to do with the fight or the stack: a word on the card, and the color of its edge. */
export interface TileFlag {
  edge: keyof typeof EDGE;
  text: string;
  /** For a card with little room. */
  short?: string;
}

/** Where the next attackers go while the player declares an attack. */
export interface AttackAim {
  target: AttackTarget;
  /** The engine lets this creature attack it. */
  reaches(id: ObjectId): boolean;
  /** This creature is picked to attack it. */
  gets(id: ObjectId): boolean;
}

/** What the table knows of its cards beyond the cards themselves. Worked out once for the view, by `TableBoard`. */
export interface TableMarks {
  aim: AttackAim | null;
  /** The most pressing first. */
  flagsOf(id: ObjectId): readonly TileFlag[];
  /** Equal cards share a pile only where they get the same answer here: aimed at, attacking and blocking alike. */
  partOf(id: ObjectId): string;
  fights(id: ObjectId): boolean;
  /** Picked as an attacker, but not yet for anything it would attack. */
  attacksNothing(id: ObjectId): boolean;
  /** Said of a creature that could attack, but not what the player aims at. */
  outOfReach(id: ObjectId): { text: string; short: string } | null;
  standingOf(card: GameObject): CombatStanding;
}

const NO_FLAGS: readonly TileFlag[] = [];

export const TableMarksContext = createContext<TableMarks>({
  aim: null,
  flagsOf: () => NO_FLAGS,
  partOf: () => "",
  fights: () => false,
  attacksNothing: () => false,
  outOfReach: () => null,
  standingOf: () => ({ type: "unknown" }),
});
export const useTableMarks = (): TableMarks => useContext(TableMarksContext);

/** Reads the enclosing `BoardInteractionContext`. */
export function useTableMarksValue(): TableMarks {
  const { t } = useTranslation("game");
  const viewer = usePerspectivePlayerId();
  const aim = useAim();
  const attacks = useAttackAssignments();
  const { attackersOf, blockersOf, pending } = useBlocks();
  const targeted = useTargetsOfTheStack();
  const combatReady = useGameStore((s) => s.gameState?.derived?.combat_ready);
  const objects = useGameStore((s) => s.gameState?.objects);
  const { validAttackerIds } = useBoardInteractionState();
  const { attackText, shortNameOf, targetName } = useTileWords();

  return useMemo(() => {
    const isReady = new Set(combatReady?.creatures);
    return {
      aim,
      flagsOf: (id) => {
        const attack = attacks.get(id), blockers = blockersOf.get(id)?.length ?? 0, blocked = attackersOf.get(id);
        const flags: TileFlag[] = [];
        if (id === pending && !blocked?.size) flags.push({ edge: "usable", text: t("solo.table.flag.pickAttacker") });
        if (targeted.has(id)) flags.push({ edge: "aimed", text: t("solo.table.flag.target") });
        if (attack !== undefined) flags.push({ edge: "attacking", ...(attack ? attackText(attack) : { text: t("solo.table.flag.attacks") }) });
        if (blockers > 0) flags.push({ edge: "attacking", text: t("solo.table.flag.blockers", { count: blockers }) });
        if (blocked?.size) {
          const name = [...blocked].map((attacker) => shortNameOf(objects?.[attacker])).join(", ");
          flags.push({ edge: "attacking", text: t("solo.table.flag.blocks", { name }) });
        }
        return flags.length > 0 ? flags : NO_FLAGS;
      },
      partOf: (id) => {
        const attack = attacks.get(id);
        return [
          attack ? attackTargetKey(attack) : attack === null,
          [...attackersOf.get(id) ?? []],
          blockersOf.get(id),
          id === pending,
          targeted.has(id),
          aim?.reaches(id),
        ].join("|");
      },
      fights: (id) => attacks.has(id) || attackersOf.has(id),
      attacksNothing: (id) => attacks.get(id) === null,
      outOfReach: (id) => (aim && validAttackerIds.has(id) && !aim.reaches(id) ? {
        text: t("solo.table.state.cantAttackTarget", { name: targetName(aim.target) }),
        short: t("solo.table.state.cantAttackTargetShort", { name: targetName(aim.target, "short") }),
      } : null),
      standingOf: (card) => {
        if (card.controller !== viewer) return { type: "opponent" };
        return combatReady ? { type: "own", role: combatReady.role, ready: isReady.has(card.id) } : { type: "unknown" };
      },
    };
  }, [aim, attackText, attackersOf, attacks, blockersOf, combatReady, objects, pending, shortNameOf, t, targetName, targeted, validAttackerIds, viewer]);
}

function useAim(): AttackAim | null {
  const target = useAttackAim();
  const byAttacker = useGameStore((s) =>
    s.waitingFor?.type === "DeclareAttackers" ? s.waitingFor.data.valid_attack_targets_by_attacker : undefined);
  const selected = useUiStore((s) => s.selectedAttackers);
  const assigned = useUiStore((s) => s.attackTargetAssignments);
  return useMemo(() => {
    if (target === null) return null;
    const key = attackTargetKey(target);
    const attackers = new Set(selected);
    const isTarget = (other: AttackTarget | null | undefined) => other != null && attackTargetKey(other) === key;
    return {
      target,
      // Without the list by attacker, every attacker may attack every target that is offered.
      reaches: (id) => byAttacker === undefined || (byAttacker[id] ?? []).some(isTarget),
      gets: (id) => attackers.has(id) && isTarget(assigned.get(id)),
    };
  }, [assigned, byAttacker, selected, target]);
}

/** Who blocks whom: as the engine has it, and as the player has picked so far. */
function useBlocks() {
  const { offer, assignments } = useBlockDraft();
  const pending = useUiStore((s) => (offer ? s.pendingBlocker : null));
  const declared = useGameStore((s) => s.gameState?.combat?.blocker_to_attacker);
  return useMemo(() => {
    const attackersOf = new Map<ObjectId, ReadonlySet<ObjectId>>(
      Object.entries(declared ?? {}).map(([blocker, attackers]) => [Number(blocker), new Set(attackers)]),
    );
    for (const [blocker, attackers] of assignments) attackersOf.set(blocker, attackers);
    return { attackersOf, blockersOf: blockersByAttacker(attackersOf), pending };
  }, [assignments, declared, pending]);
}

/** The cards that a spell or ability on the stack is aimed at. */
function useTargetsOfTheStack(): ReadonlySet<ObjectId> {
  const stack = useGameStore((s) => s.gameState?.stack);
  const details = useGameStore((s) => s.gameState?.derived?.stack_entry_details);
  return useMemo(() => new Set((stack ?? []).flatMap(({ id }) =>
    (details?.[String(id)]?.targets ?? []).flatMap(({ target, current }) =>
      ("Object" in target && current !== false ? [target.Object] : [])))), [details, stack]);
}
