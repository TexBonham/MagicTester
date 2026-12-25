interface LocaleListFormatter {
  format(values: readonly string[]): string;
}

type IntlWithListFormat = typeof Intl & {
  ListFormat: new (
    locales?: string | readonly string[],
    options?: { style: "long"; type: "conjunction" | "disjunction" },
  ) => LocaleListFormatter;
};

/**
 * Join names of seats or cards with the locale's own conjunction ("Alice and Bob",
 * "Alice und Bob", "Alice、Bob"), or with its "or". Display formatting only — the names and
 * their order come from the engine; this adds no game logic.
 */
export function joinSeatNames(names: readonly string[], language: string, link: "and" | "or" = "and"): string {
  const [first] = names;
  if (first === undefined) return "";
  if (names.length === 1) return first;
  return new (Intl as IntlWithListFormat).ListFormat(language, {
    style: "long",
    type: link === "and" ? "conjunction" : "disjunction",
  }).format(names);
}
