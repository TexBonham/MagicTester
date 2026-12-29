import { useCallback, useEffect, useMemo, useReducer, useRef, useState } from "react";

import {
  DECKS_CHANGED_EVENT,
  FEED_DECK_ORIGINS_KEY,
  STORAGE_KEY_PREFIX,
  VISIT_PLANS_KEY,
  captureSavedDeck,
  loadDeckOrigins,
  loadSavedDeckPlan,
  saveSavedDeckPlan,
} from "../constants/storage";
import { readGamePlan, type GamePlan } from "../services/gamePlan";
import { withSavedDeckLibrary } from "../services/savedDeckTransaction";

export type PlanKeeping =
  | "withDeck"
  /** The deck comes from a feed, which writes it again whenever it is read. The plan is kept for this visit. */
  | "feedDeck"
  /** The deck was deleted meanwhile. The plan is kept for this visit. */
  | "noDeck"
  /** The last change couldn't be written. It is kept until the player leaves the page. */
  | "notSaved";

export interface DeckPlan {
  deckName: string;
  /** Without any rule for a deck without a plan, which is the same. */
  plan: GamePlan;
  keeping: PlanKeeping;
}

const NO_PLAN: GamePlan = { rules: [] };

/** The plans that no saved deck can keep, by the deck's name. They end with the browser's tab. */
function visitPlans(): Record<string, unknown> {
  try {
    const plans: unknown = JSON.parse(sessionStorage.getItem(VISIT_PLANS_KEY) ?? "{}");
    return typeof plans === "object" && plans !== null ? (plans as Record<string, unknown>) : {};
  } catch {
    return {};
  }
}

function keepForVisit({ deckName, plan }: DeckPlan): void {
  try {
    sessionStorage.setItem(VISIT_PLANS_KEY, JSON.stringify({ ...visitPlans(), [deckName]: plan }));
  } catch {
    // Without room for it, the plan is there until the player leaves the page.
  }
}

function keepingOf(deckName: string): PlanKeeping {
  if (Object.hasOwn(loadDeckOrigins(), deckName)) return "feedDeck";
  return captureSavedDeck(deckName).raw === null ? "noDeck" : "withDeck";
}

function readPlan(deckName: string): DeckPlan {
  const keeping = keepingOf(deckName);
  const kept = visitPlans();
  const plan = keeping !== "withDeck" && Object.hasOwn(kept, deckName)
    ? readGamePlan(kept[deckName])
    : loadSavedDeckPlan(deckName);
  return { deckName, plan: plan ?? NO_PLAN, keeping };
}

/** The game plan of a deck, or null without a deck, and a way to change it. It is written with the deck at each change. */
export function useGamePlan(deckName: string | null): { gamePlan: DeckPlan | null; changePlan: (plan: GamePlan) => void } {
  const [version, readAgain] = useReducer((count: number) => count + 1, 0);
  const read = useMemo(
    () => (deckName === null ? null : readPlan(deckName)),
    // eslint-disable-next-line react-hooks/exhaustive-deps -- `version` stands for what is stored.
    [deckName, version],
  );
  // What the player has changed on this page, which is stored a moment later.
  const [changed, setChanged] = useState<DeckPlan | null>(null);
  const gamePlan = changed !== null && changed.deckName === deckName ? changed : read;
  const latest = useRef(gamePlan);
  useEffect(() => {
    latest.current = gamePlan;
  }, [gamePlan]);

  // The deck may be changed or deleted on this page, or in another tab.
  useEffect(() => {
    const readStored = () => {
      const shown = latest.current;
      if (shown) {
        const gone = keepingOf(shown.deckName) === "noDeck";
        if (gone && shown.keeping !== "noDeck" && shown.plan.rules.length > 0) keepForVisit(shown);
        // What is stored is older than this.
        if (!gone && shown.keeping === "notSaved") return;
      }
      setChanged(null);
      readAgain();
    };
    const readStoredElsewhere = ({ key }: StorageEvent) => {
      const own = [`${STORAGE_KEY_PREFIX}${latest.current?.deckName}`, FEED_DECK_ORIGINS_KEY];
      if (key === null || own.includes(key)) readStored();
    };
    window.addEventListener(DECKS_CHANGED_EVENT, readStored);
    window.addEventListener("storage", readStoredElsewhere);
    return () => {
      window.removeEventListener(DECKS_CHANGED_EVENT, readStored);
      window.removeEventListener("storage", readStoredElsewhere);
    };
  }, []);

  const changePlan = useCallback((plan: GamePlan) => {
    if (deckName === null) return;
    const show = (keeping: PlanKeeping) => {
      const shown = { deckName, plan, keeping };
      if (keeping === "feedDeck" || keeping === "noDeck") keepForVisit(shown);
      setChanged(shown);
    };
    const keeping = keepingOf(deckName);
    show(keeping);
    if (keeping !== "withDeck") return;
    void withSavedDeckLibrary((txn) => saveSavedDeckPlan(txn, deckName, plan)).then(
      (saved) => {
        if (saved) readAgain();
        else show("noDeck");
      },
      // Unless the player has changed it again, which is written by itself.
      () => setChanged((shown) => (shown?.plan === plan ? { ...shown, keeping: "notSaved" } : shown)),
    );
  }, [deckName]);

  return { gamePlan, changePlan };
}
