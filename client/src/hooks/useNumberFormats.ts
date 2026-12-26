import { useMemo } from "react";
import { useTranslation } from "react-i18next";

export interface NumberFormats {
  whole: (value: number) => string;
  /** With one decimal, also for a whole number. */
  one: (value: number) => string;
  /** As `one`, but a value that would be written as 0.0 is "<0.1". */
  oneOrLess: (value: number) => string;
  /** A part of a whole as a percentage. */
  share: (part: number, whole: number) => string;
}

/** Numbers as the app's language writes them. */
export function useNumberFormats(): NumberFormats {
  const { i18n: { language } } = useTranslation();
  return useMemo(() => {
    const whole = new Intl.NumberFormat(language);
    const one = new Intl.NumberFormat(language, { minimumFractionDigits: 1, maximumFractionDigits: 1 });
    const percent = new Intl.NumberFormat(language, { style: "percent", maximumFractionDigits: 0 });
    return {
      whole: (value) => whole.format(value),
      one: (value) => one.format(value),
      oneOrLess: (value) => (value > 0 && value < 0.05 ? `<${one.format(0.1)}` : one.format(value)),
      share: (part, all) => percent.format(all === 0 ? 0 : part / all),
    };
  }, [language]);
}
