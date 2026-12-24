// Stand-in until Task 5: the place of the card that is pointed at.
import { memo } from "react";
import { useTranslation } from "react-i18next";

import type { TableDensity } from "./tableDensity.ts";

export interface TablePreviewProps {
  density: TableDensity;
}

export const TablePreview = memo(function TablePreview({ density }: TablePreviewProps) {
  const { t } = useTranslation("game");
  return (
    <section
      aria-label={t("solo.table.sections.preview")}
      className="flex-none rounded-md bg-table-panel"
      style={{ height: density === "full" ? 306 : 244 }}
    />
  );
});
