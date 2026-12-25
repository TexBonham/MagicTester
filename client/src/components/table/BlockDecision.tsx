import { useTranslation } from "react-i18next";

import type { BlockDecision as Block } from "../../game/decision/useActionDecision.ts";
import { useCardNames } from "./cardNames.ts";
import { BoxText, DecisionCard } from "./DecisionCard.tsx";

/** Declaring blocks: a creature is clicked, then the attacker that it blocks. */
export function BlockDecision({ decision: { blocks, pendingBlocker, confirm, clear, none } }: { decision: Block }) {
  const { t } = useTranslation("game");
  const namesOf = useCardNames();
  const count = blocks.length;
  return (
    <DecisionCard
      title={count === 0 ? t("solo.table.decide.chooseBlockers") : t("solo.table.decide.blockers", { count })}
      main={{
        ...confirm,
        action: "confirmBlockers",
        goes: "attack",
        label: t("solo.table.decide.confirmBlocks"),
        disabled: confirm.disabled || count === 0,
      }}
      second={count > 0
        ? { ...clear, action: "resetBlocks", label: t("solo.table.decide.clearBlocks") }
        : {
            ...none,
            action: none.stage === "ask" ? "blockNone" : "blockNoneConfirm",
            label: t(none.stage === "ask" ? "solo.table.decide.noBlock" : "solo.table.decide.noBlockConfirm"),
          }}
    >
      <BoxText>
        {pendingBlocker === null
          ? t("solo.table.decide.howToBlock")
          : t("solo.table.decide.blockWhich", { name: namesOf([pendingBlocker]).join() })}
      </BoxText>
    </DecisionCard>
  );
}
