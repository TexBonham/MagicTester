import { useCallback, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";

import { useRunDate } from "../../hooks/useRunDate";
import { isUnreadable, type ListedRun } from "../../services/botRuns";
import { menuButtonClass } from "../menu/buttonStyles";
import { SoloNotice } from "../solo/SoloCardCheck";
import { ConfirmDialog } from "../ui/ConfirmDialog";
import { RunFacts } from "./RunFacts";
import { runAddress } from "./runAddress";

/** How many runs are shown before the player asks for all: the decks to choose from come below. */
const LATEST = 3;

interface RunListProps {
  /** Newest first. */
  runs: readonly ListedRun[];
  onDelete: (id: string) => Promise<void>;
  /** Called with the older run first. */
  onCompare: (first: string, second: string) => void;
  /** Told of the heading, which the page may give the focus to. */
  headingRef?: (heading: HTMLHeadingElement | null) => void;
}

/** The runs that are over: open one, delete one, or pick two to compare. */
export function RunList({ runs, onDelete, onCompare, headingRef: tellHeading }: RunListProps) {
  const { t } = useTranslation("game");
  const dateOf = useRunDate();
  const headingId = useId();
  const headingRef = useRef<HTMLHeadingElement>(null);
  const keepHeading = useCallback((heading: HTMLHeadingElement | null) => {
    headingRef.current = heading;
    tellHeading?.(heading);
  }, [tellHeading]);
  const [showsAll, setShowsAll] = useState(false);
  const [picked, setPicked] = useState<readonly string[]>([]);
  // Kept after the answer, so that the dialog fades out with its text.
  const [question, setQuestion] = useState<{ run: ListedRun; open: boolean } | null>(null);
  const [deleteFailed, setDeleteFailed] = useState(false);

  const nameOf = (run: ListedRun) =>
    isUnreadable(run) ? dateOf(run) : t("bots.list.run", { deck: run.deck_name, date: dateOf(run) });
  // A picked run stays in sight, or the other boxes would be locked without a reason to see.
  const shown = showsAll ? runs : runs.filter(({ id }, index) => index < LATEST || picked.includes(id));
  const comparable = runs.filter((run) => !isUnreadable(run) && run.counted > 0);
  // In the list's order, and without a run that is gone.
  const chosen = comparable.filter(({ id }) => picked.includes(id));
  const [newer, older] = chosen;

  const pick = (id: string) =>
    setPicked(picked.includes(id) ? picked.filter((other) => other !== id) : [...chosen.map((run) => run.id), id]);
  const deleteAsked = async (run: ListedRun) => {
    setQuestion({ run, open: false });
    setDeleteFailed(false);
    try {
      await onDelete(run.id);
      // The button that asked is gone with its run.
      headingRef.current?.focus();
    } catch {
      setDeleteFailed(true);
    }
  };

  return (
    <section className="flex flex-col gap-3">
      <h2 id={headingId} ref={keepHeading} tabIndex={-1} className="text-base font-semibold text-white outline-none">
        {t("bots.list.title")}
      </h2>
      {deleteFailed && <SoloNotice>{t("bots.list.deleteFailed")}</SoloNotice>}
      <ul
        aria-labelledby={headingId}
        className="surface-card flex flex-col divide-y divide-white/10 rounded-[10px] border border-white/10"
      >
        {shown.map((run) => (
          <li key={run.id} className="flex flex-wrap items-center gap-x-4 gap-y-2 px-4 py-3">
            {comparable.length > 1 && comparable.includes(run) && (
              // 44px around the box for a finger, without room of its own.
              <label className="-m-3 flex shrink-0 cursor-pointer p-3">
                <input
                  type="checkbox"
                  aria-label={t("bots.list.pick", { run: nameOf(run) })}
                  checked={picked.includes(run.id)}
                  disabled={older !== undefined && !picked.includes(run.id)}
                  onChange={() => pick(run.id)}
                  className="h-5 w-5 accent-indigo-500 disabled:opacity-40"
                />
              </label>
            )}
            {isUnreadable(run) ? (
              <div className="min-w-0 flex-1 basis-56">
                <h3 className="text-base font-semibold text-white">{dateOf(run)}</h3>
                <p className="text-sm text-slate-200">{t("bots.cantRead")}</p>
              </div>
            ) : <RunFacts run={run} />}
            <div className="ml-auto flex shrink-0 gap-2">
              {!isUnreadable(run) && (
                <Link
                  to={runAddress(run.id)}
                  aria-label={t("bots.list.openRun", { run: nameOf(run) })}
                  className={menuButtonClass({ tone: "neutral", size: "xs" })}
                >
                  {t("bots.list.open")}
                </Link>
              )}
              <button
                type="button"
                onClick={() => setQuestion({ run, open: true })}
                aria-label={t("bots.list.deleteRun", { run: nameOf(run) })}
                className={menuButtonClass({ tone: "neutral", size: "xs", ghost: true })}
              >
                {t("bots.list.delete")}
              </button>
            </div>
          </li>
        ))}
      </ul>
      {(comparable.length > 1 || shown.length < runs.length) && (
        <div className="flex flex-wrap items-center gap-3">
          {comparable.length > 1 && (
            <>
              <button
                type="button"
                onClick={() => older && onCompare(older.id, newer.id)}
                disabled={!older}
                className={menuButtonClass({ tone: "neutral", size: "xs", disabled: !older })}
              >
                {t("bots.list.compare")}
              </button>
              <p className="text-xs leading-5 text-slate-400">{t("bots.list.compareHint")}</p>
            </>
          )}
          {shown.length < runs.length && (
            <button
              type="button"
              onClick={() => setShowsAll(true)}
              className={menuButtonClass({ tone: "neutral", size: "xs", ghost: true, className: "ml-auto" })}
            >
              {t("bots.list.showAll", { count: runs.length })}
            </button>
          )}
        </div>
      )}
      {question && (
        <ConfirmDialog
          open={question.open}
          title={t("bots.list.deleteTitle")}
          message={t("bots.list.deleteMessage", { run: nameOf(question.run) })}
          confirmLabel={t("bots.list.delete")}
          onConfirm={() => void deleteAsked(question.run)}
          onCancel={() => setQuestion({ ...question, open: false })}
        />
      )}
    </section>
  );
}
