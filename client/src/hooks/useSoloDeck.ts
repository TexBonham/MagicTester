import { useTranslation } from "react-i18next";

import type { SoloPracticePanelProps } from "../components/solo/SoloPracticePanel";
import { isRandomDeckSelection } from "../constants/storage";
import type { UseAiDeckCatalogResult } from "../services/aiDeckCatalog";
import type { DeckCompatibilityResult } from "../services/deckCompatibility";
import { useSoloCardCheck } from "./useSoloCardCheck";

/**
 * The chosen deck as `SoloPracticePanel` shows it: its name, why it can't be played, and what is known about its
 * cards. `compat` is the deck list's answer about it, `catalog` the decks that a random one is drawn from.
 */
export function useSoloDeck(
  deckName: string | null,
  compat: DeckCompatibilityResult | null,
  catalog: Pick<UseAiDeckCatalogResult, "candidates" | "loading">,
): Pick<SoloPracticePanelProps, "deckName" | "deckProblem" | "cardCheck"> {
  const { t } = useTranslation("game");
  const cardCheck = useSoloCardCheck(deckName);

  if (isRandomDeckSelection(deckName)) {
    const nothingToDraw = !catalog.loading && catalog.candidates.length === 0;
    return {
      deckName: t("gameSetup.deckPreview.randomTitle"),
      deckProblem: nothingToDraw ? t("gameSetup.noLegalAiDecks.withFormat", { format: "Commander" }) : null,
      cardCheck,
    };
  }
  const refused = compat?.selected_format_compatible === false;
  return {
    deckName,
    deckProblem: refused
      ? compat.selected_format_reasons[0] ?? t("gameSetup.deckNotLegal", { format: "Commander" })
      : null,
    cardCheck,
  };
}
