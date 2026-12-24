// Stand-in until Task 6: the names on the stack, the next to resolve first.
import { memo } from "react";
import { useTranslation } from "react-i18next";

import { useDisplayStack } from "../../game/decision/useDisplayStack.ts";

export const TableStack = memo(function TableStack() {
  const { t } = useTranslation("game");
  const stack = useDisplayStack();
  return (
    <section
      aria-label={t("solo.table.sections.stack")}
      data-testid="stack-panel"
      className="min-h-24 flex-none rounded-md bg-table-panel px-3.5 py-3"
    >
      <h2 className="mb-2 font-semibold">{t("solo.table.sections.stack")}</h2>
      {stack.length === 0
        ? <p className="text-table-quiet">{t("solo.table.empty")}</p>
        : stack.map((entry) => <p key={entry.id} data-stack-entry={entry.id}>{entry.name}</p>)}
    </section>
  );
});
