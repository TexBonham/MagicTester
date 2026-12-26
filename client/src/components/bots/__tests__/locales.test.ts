import { describe, expect, it } from "vitest";

import { SUPPORTED_LNGS, resources } from "../../../i18n/resources";

type Texts = { [key: string]: string | Texts };

function flat(texts: Texts, prefix = ""): [string, string][] {
  return Object.entries(texts).flatMap(([key, value]) =>
    typeof value === "string" ? [[`${prefix}${key}`, value] as [string, string]] : flat(value, `${prefix}${key}.`));
}
const botTexts = (language: string) =>
  new Map([
    ...flat((resources[language].game as { bots: Texts }).bots, "game.bots."),
    ...flat((resources[language].menu as { home: { bots: Texts } }).home.bots, "menu.home.bots."),
  ]);
const placeholders = (text: string) => (text.match(/\{\{[^}]+\}\}/g) ?? []).sort();

const english = botTexts("en");

// `resources.test.ts` compares the keys of all catalogs; this looks at what is behind them.
describe.each(SUPPORTED_LNGS.filter((language) => language !== "en"))("Bot Testing in %s", (language) => {
  it("has every text, with the same values in it", () => {
    const texts = botTexts(language);
    expect([...texts.keys()]).toEqual([...english.keys()]);
    for (const [key, text] of texts) expect([key, placeholders(text)]).toEqual([key, placeholders(english.get(key)!)]);
  });

  it("has no English left over", () => {
    const words = (text: string) => text.replace(/\{\{[^}]+\}\}/g, "").match(/\p{L}+/gu);
    const same = [...botTexts(language)].filter(([key, text]) => words(text) && text === english.get(key));
    expect(same).toEqual([]);
  });
});
