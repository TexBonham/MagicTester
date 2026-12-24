// Stand-in until Task 6: the place of the log.
import { memo } from "react";
import { useTranslation } from "react-i18next";

export const TableLog = memo(function TableLog() {
  const { t } = useTranslation("game");
  return (
    <section aria-label={t("solo.table.sections.log")} className="min-h-0 flex-1 overflow-hidden rounded-md bg-table-panel px-3.5 py-3">
      <h2 className="mb-2 font-semibold">{t("solo.table.sections.log")}</h2>
    </section>
  );
});
