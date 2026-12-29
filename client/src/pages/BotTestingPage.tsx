import { useCallback, useEffect, useRef, useState, type Dispatch, type SetStateAction } from "react";
import { useTranslation } from "react-i18next";
import { Link, useLocation, useNavigate, useSearchParams } from "react-router";

import { useAudioContext } from "../audio/useAudioContext";
import { RunList } from "../components/bots/RunList";
import { RunProgress } from "../components/bots/RunProgress";
import { RunResults } from "../components/bots/RunResults";
import { RunSetup, type KeptSettings, type PlanSettings, type RunChoices, type StartFailure } from "../components/bots/RunSetup";
import type { ResultsState } from "../components/bots/gamePlace";
import { runAddress } from "../components/bots/runAddress";
import { MenuPanel, MenuShell } from "../components/menu/MenuShell";
import { MyDecks } from "../components/menu/MyDecks";
import { menuButtonClass } from "../components/menu/buttonStyles";
import { SoloNotice } from "../components/solo/SoloCardCheck";
import { ACTIVE_DECK_KEY, isRandomDeckSelection } from "../constants/storage";
import { goingRun, isLost, useBotRuns, type BotRuns } from "../hooks/useBotRuns";
import { useGamePlan } from "../hooks/useGamePlan";
import { useRunResults } from "../hooks/useRunResults";
import { useSoloDeck } from "../hooks/useSoloDeck";
import { buildSoloDeckList, type DeckListPayload } from "../providers/GameProvider";
import { catalogRequestKey, useAiDeckCatalog, useSettledAiCatalog } from "../services/aiDeckCatalog";
import {
  DEFAULT_GAMES, NoAnswerError, isGoing, isPlanLeftOut, loadPlanChoices, suggestPlan, type RunHeader,
} from "../services/botRuns";
import type { DeckCompatibilityResult } from "../services/deckCompatibility";
import { useCardDataStore } from "../stores/cardDataStore";
import { FORMAT_DEFAULTS } from "../stores/multiplayerStore";

/**
 * Bot Testing (`/bots`): the player sets up a run of bot games, follows it and finds the earlier ones. The program
 * that serves the app plays and keeps the runs; this page sends the settings and shows what it answers. With `run`
 * in the address it shows that run, with two of them both.
 */
export function BotTestingPage() {
  const { t } = useTranslation("game");
  const [searchParams] = useSearchParams();
  const bots = useBotRuns();
  useAudioContext("menu");
  // The card check needs the card data, also when the page is opened by its address.
  useEffect(() => {
    void useCardDataStore.getState().warm();
  }, []);

  const [startedId, setStartedId] = useState<string | null>(null);
  const forgetStarted = useCallback(() => setStartedId(null), []);
  const [settings, setSettings] = useState<KeptSettings>({
    games: String(DEFAULT_GAMES), opponents: 1, planUse: "with",
  });
  const endRef = useRef<HTMLDivElement>(null);
  const going = isLost(bots.connection) ? undefined : goingRun(bots.runs);
  // Two at most, and not the same one twice.
  const opened = [...new Set(searchParams.getAll("run"))].slice(0, 2);
  const headingRef = useFocusAtChange(opened.join(" "));

  const stop = async (id: string) => {
    await bots.stop(id);
    // Stop is gone with the run's progress.
    endRef.current?.focus();
  };

  return (
    <MenuShell title={t("bots.title")} description={t("bots.description")} layout="stacked">
      {bots.connection === "absent" ? (
        <p className="text-sm text-slate-200">{t("bots.unavailable")}</p>
      ) : (
        <div className="flex w-full flex-col gap-6">
          {bots.connection === "closed" && <SoloNotice>{t("bots.closed")}</SoloNotice>}
          {bots.connection === "silent" && <SoloNotice>{t("bots.silent")}</SoloNotice>}
          {bots.connection === "unreadable" && <SoloNotice>{t("bots.list.unreadable")}</SoloNotice>}
          {going && (
            <RunProgress
              key={going.id} run={going} takesFocus={going.id === startedId} onFocusTaken={forgetStarted}
              onStop={() => stop(going.id)}
            />
          )}
          {/* Always there, or a screen reader would miss what appears in it. */}
          <div ref={endRef} role="status" tabIndex={-1} className={bots.ended ? "outline-none" : "sr-only"}>
            {bots.ended && <EndedRun run={bots.ended} opened={opened.includes(bots.ended.id)} />}
          </div>
          {opened.length > 0
            ? <OpenedRuns ids={opened} bots={bots} headingRef={headingRef} />
            : (
              <SetUpAndList
                bots={bots} going={going !== undefined} settings={settings} headingRef={headingRef}
                onSettings={setSettings} onStarted={setStartedId}
              />
            )}
        </div>
      )}
    </MenuShell>
  );
}

type HeadingRef = (heading: HTMLHeadingElement | null) => void;

/**
 * For the heading of what the page shows: it takes the focus when the page changes to something else, as the link that
 * led there is gone. Not when the page is opened. A heading that comes later, once there is something to show, takes it
 * then, unless the player has gone on in the meantime.
 */
function useFocusAtChange(shown: string): HeadingRef {
  const heading = useRef<HTMLHeadingElement>(null);
  const before = useRef(shown);
  const due = useRef(false);
  const give = useCallback(() => {
    if (!due.current || !heading.current) return;
    due.current = false;
    if (document.activeElement === document.body) heading.current.focus();
  }, []);
  useEffect(() => {
    if (before.current === shown) return;
    before.current = shown;
    due.current = true;
    give();
  }, [give, shown]);
  return useCallback((element) => {
    heading.current = element;
    give();
  }, [give]);
}

function EndedRun({ run, opened }: { run: RunHeader; opened: boolean }) {
  const { t } = useTranslation("game");
  const { deck_name: deck, finished, games } = run;
  return (
    <MenuPanel className="flex flex-wrap items-center justify-between gap-x-4 gap-y-2 px-4 py-4">
      <p className="min-w-0 text-sm break-words text-slate-200">
        {run.state === "Stopped"
          ? t("bots.progress.stopped", { deck, finished, games })
          : t("bots.progress.done", { deck, count: games })}
      </p>
      {finished > 0 && !opened && (
        <Link to={runAddress(run.id)} className={menuButtonClass({ tone: "emerald", size: "sm" })}>
          {t("bots.progress.results")}
        </Link>
      )}
    </MenuPanel>
  );
}

function OpenedRuns({ ids, bots, headingRef }: { ids: string[]; bots: BotRuns; headingRef: HeadingRef }) {
  const { t } = useTranslation("game");
  const { results: opened, outdated, tryAgain } = useRunResults(ids, bots);
  const cameFrom = useLocation().state as ResultsState | null;
  return (
    <div className="flex flex-col items-start gap-4">
      <Link to="/bots" className={menuButtonClass({ tone: "neutral", size: "xs" })}>{t("bots.back")}</Link>
      {(opened.status === "failed" || outdated) && (
        <>
          <SoloNotice>{t("bots.results.readFailed")}</SoloNotice>
          <button type="button" onClick={tryAgain} className={menuButtonClass({ tone: "neutral", size: "sm" })}>
            {t("bots.results.tryAgain")}
          </button>
        </>
      )}
      {opened.status === "read" && (
        <RunResults
          runs={opened.runs} comparison={opened.comparison} build={bots.lab?.build ?? null} headingRef={headingRef}
          returnTo={cameFrom?.place}
        />
      )}
      {opened.status === "reading" && !isLost(bots.connection) && (
        <p className="text-sm text-slate-200">{t("bots.results.reading")}</p>
      )}
      {opened.status === "gone" && <p className="text-sm text-slate-200">{t("bots.gone")}</p>}
      {opened.status === "unreadable" && <p className="text-sm text-slate-200">{t("bots.cantRead")}</p>}
    </div>
  );
}

interface SetUpAndListProps {
  bots: BotRuns;
  going: boolean;
  settings: KeptSettings;
  headingRef: HeadingRef;
  onSettings: Dispatch<SetStateAction<KeptSettings>>;
  onStarted: (id: string) => void;
}

function SetUpAndList({ bots, going, settings, headingRef, onSettings, onStarted }: SetUpAndListProps) {
  const { t } = useTranslation(["game", "multiplayer"]);
  const navigate = useNavigate();
  const [activeDeck, setActiveDeck] = useState(() => localStorage.getItem(ACTIVE_DECK_KEY));
  const [compat, setCompat] = useState<DeckCompatibilityResult | null>(null);
  const [failure, setFailure] = useState<StartFailure | null>(null);
  const [starting, setStarting] = useState(false);
  const catalog = useAiDeckCatalog({ selectedFormat: "Commander", selectedMatchType: "Bo1" });
  const settledCatalog = useSettledAiCatalog(catalog, catalogRequestKey("Commander", "Bo1"));
  const deck = useSoloDeck(activeDeck, compat, catalog);
  const cardDataLoading = useCardDataStore((s) => s.status) === "loading";
  const { gamePlan, changePlan } = useGamePlan(isRandomDeckSelection(activeDeck) ? null : activeDeck);

  /** A deck that has a plan is played with it, unless the player says otherwise for this deck. */
  const resetPlanUse = useCallback(() => onSettings((before) => ({ ...before, planUse: "with" })), [onSettings]);
  // Stable, as every deck tile gets them.
  const chosenDeck = useRef(activeDeck);
  const selectDeck = useCallback((name: string) => {
    if (name !== chosenDeck.current) resetPlanUse();
    chosenDeck.current = name;
    setActiveDeck(name);
    localStorage.setItem(ACTIVE_DECK_KEY, name);
    // The reason was about the deck before it.
    setFailure(null);
  }, [resetPlanUse]);
  const editDeck = useCallback((name: string) => {
    void navigate(`/deck-builder?${new URLSearchParams({ deck: name, format: "commander", returnTo: "/bots" })}`);
  }, [navigate]);

  const startWith = async (
    deckName: string, { games, opponents, events, plan }: RunChoices,
  ): Promise<StartFailure | null> => {
    let list;
    try {
      list = await buildSoloDeckList(t, deckName, opponents, events);
    } catch (error) {
      return { type: "NoDeckList", reason: error instanceof Error ? error.message : String(error) };
    }
    try {
      const asked = { deck_name: list.deckName, deck_list: list.deckList, games, ...(plan && { plan }) };
      const outcome = await bots.start(asked);
      if (outcome.type === "Refused") return outcome.reason;
      onStarted(outcome.run.id);
      return isPlanLeftOut(asked, outcome.run) ? { type: "PlanLeftOut" } : null;
    } catch (error) {
      // The page says by itself that the window is closed.
      return error instanceof NoAnswerError ? null : { type: "Unexplained" };
    }
  };
  /** Asks the program about the deck's plan. Its opponents and events have nothing to do with it. */
  const askAboutPlan = async <T,>(question: (deckList: DeckListPayload) => Promise<T>, deckName: string): Promise<T> => {
    const { deckList } = await buildSoloDeckList(t, deckName, 1, []);
    return question(deckList).catch((error: unknown) => {
      // Then the page finds out that the window is closed, and says so.
      if (error instanceof NoAnswerError) void bots.refresh();
      throw error;
    });
  };
  const plan: PlanSettings | null = gamePlan && {
    gamePlan,
    onChange: (changed) => {
      changePlan(changed);
      if (changed.rules.length === 0 || gamePlan.plan.rules.length === 0) resetPlanUse();
      // The reason was about the plan before it.
      setFailure(null);
    },
    loadChoices: (rules) => askAboutPlan((deckList) => loadPlanChoices(deckList, { rules }), gamePlan.deckName),
    suggest: () => askAboutPlan(suggestPlan, gamePlan.deckName).catch(() => ({ type: "Refused", reason: { type: "Unexplained" } })),
  };
  const run = async (choices: RunChoices) => {
    // The deck that the page names, also when another tab has made another one active.
    if (activeDeck === null) return;
    setFailure(null);
    setStarting(true);
    setFailure(await startWith(activeDeck, choices));
    setStarting(false);
  };
  const status = going ? "runGoesOn"
    : starting ? "starting"
    : cardDataLoading || bots.connection === "asking" || isLost(bots.connection) ? "waiting"
    : "ready";
  // No reason any more once the run that was in the way is over.
  const isOver = failure?.type === "AnotherRunIsGoingOn"
    && !bots.runs.some((other) => other.id === failure.id && isGoing(other));
  const earlier = bots.runs.filter((other) => !isGoing(other));

  return (
    // As on the setup page: `grid-cols-1` keeps the deck grid from widening a phone's page.
    <div className="grid w-full grid-cols-1 gap-6 md:grid-cols-[minmax(0,1fr)_280px]">
      <div className="flex min-w-0 flex-col gap-6">
        {earlier.length > 0 && (
          <RunList
            runs={earlier}
            headingRef={headingRef}
            onDelete={bots.remove}
            onCompare={(first, second) => void navigate(runAddress(first, second))}
          />
        )}
        <MyDecks
          mode="select"
          selectedFormat="Commander"
          selectedMatchType="Bo1"
          onSelectDeck={selectDeck}
          onEditDeck={editDeck}
          activeDeckName={activeDeck}
          randomSelectionMode="defer"
          bare
          onActiveDeckCompatChange={setCompat}
          aiCatalog={settledCatalog}
        />
      </div>
      {/* With events and a game plan it is higher than a window, so it scrolls by itself beside the decks. */}
      <div className="thin-scrollbar order-first md:sticky md:top-8 md:order-last md:max-h-[calc(100dvh-4rem)] md:self-start md:overflow-y-auto">
        <MenuPanel className="px-4 py-4">
          <RunSetup
            {...deck}
            startingLife={FORMAT_DEFAULTS.Commander.starting_life}
            lab={bots.lab}
            status={status}
            failure={isOver ? null : failure}
            settings={settings}
            plan={plan}
            onChange={(changed) => {
              onSettings(changed);
              // The reason was about the settings before it.
              setFailure(null);
            }}
            onEditDeck={() => activeDeck && editDeck(activeDeck)}
            onRun={(choices) => void run(choices)}
          />
        </MenuPanel>
      </div>
    </div>
  );
}
