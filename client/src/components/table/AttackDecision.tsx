import { useTranslation } from "react-i18next";

import type { AttackTarget } from "../../adapter/types.ts";
import type { AttackDecision as Attack } from "../../game/decision/useActionDecision.ts";
import { useUiStore } from "../../stores/uiStore.ts";
import { attackTargetKey } from "../../utils/combat.ts";
import { useAttackRequirements } from "../combat/useAttackRequirements.ts";
import { useAttackTargets } from "./attackAim.ts";
import { useCardNames, useNameList } from "./cardNames.ts";
import { BoxText, DecisionCard } from "./DecisionCard.tsx";
import { EDGE, FOCUS_RING } from "./tableTheme.ts";
import { useAimedAttack, type AimedAttack } from "./useAimedAttack.ts";

/** Declaring an attack: an opponent is clicked, then the creatures that go there. */
export function AttackDecision({ decision }: { decision: Attack }) {
  const { t } = useTranslation("game");
  const namesOf = useCardNames();
  const list = useNameList();
  const attack = useAimedAttack(decision.attackers);
  const { byObject: requirements } = useAttackRequirements();
  const mustAttack = [...requirements.values()].filter(({ status }) => status === "pending").map(({ objectId }) => objectId);

  const count = decision.attackers.length;
  const damage = [...attack.totals.values()].reduce((sum, target) => sum + target.damage, 0);
  const title = count === 0 ? t("solo.table.decide.chooseAttackers") : t("solo.table.decide.attackSum", {
    attackers: t("solo.table.decide.attackers", { count }),
    damage: t("solo.table.decide.damage", { count: damage }),
  });

  return (
    <DecisionCard
      title={title}
      main={{
        action: "confirmAttackers",
        goes: "attack",
        label: t("solo.table.decide.confirmAttack"),
        disabled: decision.disabled || count === 0 || attack.withoutTarget.length > 0 || attack.unable.length > 0,
        press: () => decision.confirm(attack.assignments),
      }}
      second={{
        ...decision.none,
        action: decision.none.stage === "ask" ? "attackNone" : "attackNoneConfirm",
        label: t(decision.none.stage === "ask" ? "solo.table.decide.noAttack" : "solo.table.decide.noAttackConfirm"),
      }}
      more={[{
        action: "attackAll",
        label: t("solo.table.decide.attackAll"),
        disabled: decision.disabled || attack.sendEverything === null,
        press: () => attack.sendEverything?.(),
      }]}
    >
      {attack.withoutTarget.length > 0 && (
        <BoxText>{t("solo.table.decide.withoutTarget", { names: list(namesOf(attack.withoutTarget)) })}</BoxText>
      )}
      {attack.unable.length > 0 && <BoxText>{t("solo.table.decide.unable", { names: list(namesOf(attack.unable)) })}</BoxText>}
      {mustAttack.length > 0 && <BoxText>{t("solo.table.decide.mustAttack", { names: list(namesOf(mustAttack)) })}</BoxText>}
      <BoxText>{t("solo.table.decide.howToAttack")}</BoxText>
      <OtherTargets attack={attack} disabled={decision.disabled} />
    </DecisionCard>
  );
}

const isNoPlayer = (target: AttackTarget) => target.type !== "Player";

/** Battles and planeswalkers that can be attacked. The players are the lines at the top of the table. */
function OtherTargets({ attack: { aim, totals }, disabled }: { attack: AimedAttack; disabled: boolean }) {
  const { t } = useTranslation("game");
  const namesOf = useCardNames();
  const setAttackAim = useUiStore((s) => s.setAttackAim);
  const targets = useAttackTargets().filter(isNoPlayer);
  if (targets.length === 0) return null;
  return (
    <div className="flex flex-col gap-1.5">
      <BoxText>{t("solo.table.decide.otherTargets")}</BoxText>
      {targets.map((target) => {
        const key = attackTargetKey(target);
        const aimed = aim !== null && attackTargetKey(aim) === key;
        const coming = totals.get(key);
        const note = coming ? t("solo.table.damageComing", { count: coming.damage }) : aimed ? t("solo.table.attackersGoHere") : null;
        const name = namesOf([target.data]).join();
        return (
          <button
            key={key}
            type="button"
            data-corner-press={`aim-${key}`}
            disabled={disabled}
            aria-pressed={aimed}
            aria-label={[name, note].filter(Boolean).join(", ")}
            onClick={() => setAttackAim(target)}
            style={aimed || coming ? { borderColor: EDGE.attacking } : undefined}
            className={`flex min-h-10 cursor-pointer items-center justify-between gap-2 rounded-md border border-table-outline px-2.5 py-1 text-left hover:bg-white/5 ${FOCUS_RING}`}
          >
            <span className="font-medium">{name}</span>
            {note && <span className="flex-none text-[13px] font-semibold" style={{ color: EDGE.attacking }}>{note}</span>}
          </button>
        );
      })}
    </div>
  );
}
