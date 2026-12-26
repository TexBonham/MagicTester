import { useTranslation } from "react-i18next";

import type { RunHeader } from "../services/botRuns";

/** When a run was started, in the app's language. */
export function useRunDate(): (run: RunHeader) => string {
  const { i18n } = useTranslation();
  return ({ started }) =>
    new Date(started).toLocaleString(i18n.language, { dateStyle: "medium", timeStyle: "short" });
}
