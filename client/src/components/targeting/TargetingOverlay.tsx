import { AnimatePresence, motion } from "framer-motion";
import { Fragment, useCallback, useEffect, useId, useLayoutEffect, useRef, useState } from "react";
import type { ReactNode, RefObject } from "react";
import { useTranslation } from "react-i18next";

import { useTargetingPrompt, type TargetingCaption } from "../../game/decision/useTargetingPrompt.ts";
import { getSeatColor } from "../../hooks/useSeatColor.ts";
import { useGameStore } from "../../stores/gameStore.ts";
import { useTargetingPromptStore } from "../../stores/targetingPromptStore.ts";
import type { BoardChoiceIntent } from "../../viewmodel/gameStateView.ts";
import { GAME_Z_LAYER } from "../../constants/ui.ts";
import { flattenRichLabel, RichLabel } from "../mana/RichLabel.tsx";
import { DialogShell } from "../modal/DialogShell.tsx";
import { useDialogSurface } from "../modal/dialogSurface.ts";
import { PriorZoneChoices } from "../modal/PriorZoneChoices.tsx";

/** Ties the disclosure button to the panel it opens (`aria-controls`). */
const DESCRIPTION_PANEL_ID = "targeting-description-panel";

/**
 * Where the board-choice buttons go: this overlay is portaled over the whole
 * window, but they belong over the board column (a docked log narrows it) and
 * above the local player's plate, which grows with the screen.
 */
function useBoardChoiceAnchor(
  actionsRef: RefObject<HTMLDivElement | null>,
  promptRef: RefObject<HTMLDivElement | null>,
  boardRef: RefObject<HTMLDivElement | null> | undefined,
  plate: HTMLElement | null | undefined,
  visible: boolean,
) {
  useLayoutEffect(() => {
    const actions = actionsRef.current;
    const prompt = promptRef.current;
    const column = boardRef?.current;
    if (!visible || !actions || !column) return;
    let frame = 0;
    let left = -1;
    let right = -1;
    let clearance = -1;
    let nudge = 0;
    // How far the choices' tap areas reach past their faces (an uncapped touch-phone area grows to 44px from
    // the padding box, index.css), worked out again only when a choice changes size or the choices
    // change. Wrapped lines keep that much between them (at least main's 1rem), so no choice's tap
    // area reaches over a choice in the line above or below (Cancel reaches down).
    // A phone's layout zoom is 1, so the area's px are the row's.
    let reach = 0;
    let placed = "";
    let scanned = 0;
    const readReach = () => {
      reach = Math.max(0, ...Array.from(actions.querySelectorAll<HTMLElement>(":scope > button"), (choice) =>
        getComputedStyle(choice, "::before").position === "absolute" ? 44 - choice.clientHeight : 0));
      const rowGap = reach > 0 ? `max(1rem, ${Math.ceil(reach)}px)` : "";
      if (actions.style.rowGap !== rowGap) actions.style.rowGap = rowGap;
      placed = "";
    };
    const sized = new ResizeObserver(readReach);
    const watchChoices = () => {
      sized.disconnect();
      for (const choice of actions.querySelectorAll(":scope > button")) sized.observe(choice);
      readReach();
    };
    const changed = new MutationObserver(watchChoices);
    changed.observe(actions, { childList: true });
    watchChoices();
    const measure = () => {
      const board = column.getBoundingClientRect();
      const hud = plate?.getBoundingClientRect();
      const nextLeft = board.width ? Math.round(board.left) : 0;
      const nextRight = board.width ? Math.round(window.innerWidth - board.right) : 0;
      // A plate dragged to the top edge must not push the choices off screen
      // or over the instruction: the row stays below the prompt's bottom edge.
      const promptBottom = prompt?.getBoundingClientRect().bottom ?? 0;
      const nextClearance = hud?.height
        ? Math.max(0, Math.min(
          Math.ceil(window.innerHeight - hud.top) + 8,
          window.innerHeight - actions.offsetHeight - 8 - Math.max(promptBottom, 0),
        ))
        : 0;
      if (nextLeft !== left) {
        actions.style.left = `${nextLeft}px`;
        if (prompt) prompt.style.left = `${nextLeft}px`;
      }
      if (nextRight !== right) {
        actions.style.right = `${nextRight}px`;
        if (prompt) prompt.style.right = `${nextRight}px`;
      }
      if (nextClearance !== clearance) actions.style.setProperty("--board-choice-plate-clearance", `${nextClearance}px`);
      // An uncapped phone choice grows its tap area upward to 44px (index.css), so the row is placed with
      // that reach counted. Where the plate, a control or a card sits within the reach above the row
      // (and not lower), the row moves down by the overlap (a few px at most), so it keeps every tap
      // on its own face and the uncapped choice keeps its 44px. A control or card the row's own faces
      // already lie over (the action rail beside a phone on its side, a stack card under the row)
      // cannot be cleared that way: the choices over it grow no tap area, as on main, rather than
      // take what is left of its taps.
      // Looked at again when the row or the plate moves or resizes, and a few times a second for
      // cards and controls arriving around it, not on every frame.
      const row = actions.getBoundingClientRect();
      const restingTop = row.top - nudge;
      const reachTop = restingTop - reach;
      const key = [row.left, restingTop, row.right, row.bottom - nudge, hud?.left ?? 0, hud?.top ?? 0, hud?.right ?? 0, hud?.bottom ?? 0, reach].map(Math.round).join();
      const now = performance.now();
      if (key !== placed || now - scanned >= RESCAN_MS) {
        placed = key;
        scanned = now;
        let overlap = hud?.height && hud.left < row.right && hud.right > row.left && hud.bottom <= restingTop
          ? hud.bottom - reachTop : 0;
        for (const choice of actions.querySelectorAll<HTMLElement>(":scope > button")) {
          // Each choice by its own reach; Cancel reaches down, not up.
          const area = getComputedStyle(choice, "::before");
          const own = area.position === "absolute" && !((Number.parseFloat(area.bottom) || 0) < 0)
            ? 44 - choice.clientHeight : 0;
          let behind = false;
          if (own > 0) {
            const face = choice.getBoundingClientRect();
            const top = face.top - nudge;
            // Every 8px across, so a control as narrow as a phase chip is found.
            for (let x = face.left + 2; x <= face.right - 2; x += Math.min(8, Math.max(1, face.width - 4))) {
              const other = document.elementsFromPoint(x, top - own + 0.5)
                .map((element) => element.closest<HTMLElement>("button, [role='button'], [role='tab'], [role='switch'], [data-player-hud], [data-object-id]"))
                .find((element) => element && !actions.contains(element));
              if (!other) continue;
              const bottom = other.getBoundingClientRect().bottom;
              if (bottom <= top + 0.5) overlap = Math.max(overlap, bottom - (top - own));
              else behind = true;
            }
          }
          const cap = behind ? "0px" : "";
          if (choice.style.getPropertyValue("--board-choice-reach") !== cap) choice.style.setProperty("--board-choice-reach", cap);
        }
        // Never below the screen's bottom edge.
        const nextNudge = Math.max(0, Math.min(Math.ceil(overlap), Math.floor(window.innerHeight - (row.bottom - nudge))));
        if (nextNudge !== nudge) actions.style.translate = nextNudge ? `0 ${nextNudge}px` : "";
        nudge = nextNudge;
      }
      left = nextLeft;
      right = nextRight;
      clearance = nextClearance;
      // A band resize, a reflow in an adjacent row, or a HUD drag can move the
      // plate without resizing it. Follow the rendered position while choices
      // are mounted, without rerendering the prompt on each frame.
      frame = requestAnimationFrame(measure);
    };
    measure();
    return () => {
      cancelAnimationFrame(frame);
      sized.disconnect();
      changed.disconnect();
      actions.style.rowGap = "";
      actions.style.translate = "";
      for (const choice of actions.querySelectorAll<HTMLElement>(":scope > button")) choice.style.removeProperty("--board-choice-reach");
    };
  }, [actionsRef, promptRef, boardRef, plate, visible]);
}

// A phone's Cancel reaches down by what it lacks of 44px, and no further. On a phone on its side it can share the
// target buttons' row, where its face already lies over the foot of the hand button above and the top of the action
// panel below. What it lacks goes downward, onto the panel's button, which is idle while a target is chosen.
/** How often the choices look again for cards and controls arriving around them. */
const RESCAN_MS = 250;

const CANCEL_CLASS =
  "phone-hit touch-phone:before:!top-0 touch-phone:before:!bottom-[min(0px,calc(100%-44px))] pointer-events-auto touch-phone:relative rounded-lg bg-gray-700 px-6 py-2 font-semibold text-gray-200 shadow-lg transition hover:bg-gray-600";

// The catalog gate in TargetingOverlay.test.tsx iterates the list that ships.
export { TARGET_NOUN_SLUG } from "../../game/decision/useTargetingPrompt.ts";

interface TargetingOverlayProps {
  boardRef?: RefObject<HTMLDivElement | null>;
  playerHud?: HTMLElement | null;
}

/** What the player is to choose on the board: a bar over it, or the content of a box (`DialogSurfaceCtx`). */
export function TargetingOverlay(props: TargetingOverlayProps) {
  return useDialogSurface() === "box" ? <TargetingBox /> : <TargetingBar {...props} />;
}

function captionNode({ kind, text }: TargetingCaption): ReactNode {
  switch (kind) {
    case "slot":
      // The instruction's own hue, one step lighter so 12px holds the weight
      // 18px holds at cyan-400: this is the instruction continuing in a quieter
      // voice, not another piece of ambient metadata.
      return <span className="font-semibold text-cyan-300">{text}</span>;
    case "source":
    case "chooser":
      return <span className="font-medium text-amber-300">{text}</span>;
    case "damage":
      return <span className="font-semibold text-red-300">{text}</span>;
    case "mode":
      return <RichLabel text={text} size="xs" className="text-gray-300" />;
    case "description":
      return <RichLabel text={text} size="xs" className="text-gray-400" />;
  }
}

/**
 * The question in a box: the board beside it stays free for the clicks, and there is room for every
 * qualifier on a line of its own, the ability's text in full.
 */
function TargetingBox() {
  const seatOrder = useGameStore((s) => s.gameState?.seat_order);
  const prompt = useTargetingPrompt();
  if (prompt === null) return null;

  const { cancel, confirm, skip } = prompt;
  return (
    <DialogShell
      title={<RichLabel text={prompt.text} />}
      footer={(confirm || cancel || skip || prompt.keep.length > 0) && (
        <div className="flex flex-wrap gap-2 [&>button]:min-h-12 [&>button]:flex-1 [&>button]:text-base">
          {confirm && (
            <button
              type="button"
              onClick={confirm.press}
              disabled={confirm.disabled}
              className={`${confirmClass(confirm.intent)} ${BOX_BUTTON} disabled:cursor-not-allowed disabled:bg-slate-700 disabled:text-white/50`}
            >
              {confirm.label}
            </button>
          )}
          {prompt.keep.map(({ label, press }) => (
            <button key={label} type="button" onClick={press} className={`bg-emerald-800 hover:bg-emerald-700 ${BOX_BUTTON}`}>
              {label}
            </button>
          ))}
          {skip && (
            <button type="button" onClick={skip.press} className={`bg-amber-800 hover:bg-amber-700 ${BOX_BUTTON}`}>
              {skip.label}
            </button>
          )}
          {cancel && (
            <button type="button" onClick={cancel.press} className={`bg-gray-700 hover:bg-gray-600 ${BOX_BUTTON}`}>
              {cancel.label}
            </button>
          )}
        </div>
      )}
    >
      <div className="flex flex-col gap-2">
        {prompt.effect !== null && <p>{prompt.effect}</p>}
        {prompt.protects !== null && <p>{prompt.protects}</p>}
        {prompt.caption.map((entry) => <div key={entry.kind}>{captionNode(entry)}</div>)}
        {prompt.priorChoices.length > 0 && <PriorZoneChoices choices={prompt.priorChoices} />}
        {prompt.players.map(({ player, label, press }) => (
          <button
            key={player}
            type="button"
            onClick={press}
            style={{ borderColor: getSeatColor(player, seatOrder) }}
            className="rounded-lg border-2 bg-gray-900/90 px-4 py-2 text-left font-semibold text-white transition hover:bg-gray-800"
          >
            {label}
          </button>
        ))}
      </div>
    </DialogShell>
  );
}

const BOX_BUTTON = "rounded-lg px-3 py-2 font-semibold text-white transition";

function TargetingBar({ boardRef, playerHud }: TargetingOverlayProps) {
  const { t } = useTranslation("game");
  const seatOrder = useGameStore((s) => s.gameState?.seat_order);
  const prompt = useTargetingPrompt();
  const enginePrompt = prompt?.caption.find(({ kind }) => kind === "description")?.text;
  const captionKey = prompt?.caption.map(({ text }) => text).join("\n");
  const descriptionLineRef = useRef<HTMLDivElement>(null);
  const [descriptionOverflows, setDescriptionOverflows] = useState(false);
  const actionsRef = useRef<HTMLDivElement>(null);
  const promptBlockRef = useRef<HTMLDivElement | null>(null);
  useBoardChoiceAnchor(actionsRef, promptBlockRef, boardRef, playerHud, prompt !== null);
  // Offer the disclosure only when the collapsed caption actually clips. This
  // keeps short engine descriptions from presenting a control with no visible
  // effect, while measuring the live line preserves the existing truncation
  // behavior as the viewport changes.
  useLayoutEffect(() => {
    const line = descriptionLineRef.current;
    if (!line) return;

    const updateOverflow = () => {
      setDescriptionOverflows(line.scrollWidth > line.clientWidth + 1);
    };
    updateOverflow();

    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(updateOverflow);
    observer.observe(line);
    return () => observer.disconnect();
  }, [captionKey]);
  // The engine description is free-form text of unbounded length. Collapsed it
  // is the tail of a single caption line, so the line's ellipsis is what bounds
  // it; expanded it opens a panel below the bar that scrolls inside its own
  // max-height rather than growing without bound. Resetting on a new
  // description keeps a prompt the player never asked to expand from opening
  // expanded.
  const [descriptionExpanded, setDescriptionExpanded] = useState(false);
  useEffect(() => {
    setDescriptionExpanded(false);
  }, [enginePrompt]);
  const descriptionToggleAction = descriptionExpanded
    ? t("targeting.collapseDescription")
    : t("targeting.expandDescription");

  // The stack panel docks on a layer below this overlay, so this block drawn
  // over it hides the panel's header, which holds the only control that moves
  // the panel to the other side of the board (#11004). The block publishes
  // its top and bottom edges, and the panel keeps its header clear of them.
  // Two kinds of change move the edges, so they are measured on both: every
  // commit (the effect has no dependency list), which sees the page's
  // `--game-targeting-prompt-top` and this block's own content, such as a new
  // instruction or the description expanding; and every resize of the block,
  // which sees what changes without a commit, such as the viewport width
  // re-wrapping the instruction.
  const setPromptEdges = useTargetingPromptStore((s) => s.setEdges);
  const measurePromptEdges = useCallback(() => {
    const block = promptBlockRef.current;
    if (!block) return;
    const { top, bottom } = block.getBoundingClientRect();
    setPromptEdges({ topPx: top, bottomPx: bottom });
  }, [setPromptEdges]);
  useLayoutEffect(() => measurePromptEdges());
  // A ref callback rather than an effect: the block exists only past the early
  // returns below, and the callback's cleanup runs exactly when the block
  // leaves the DOM, which is when the published edges must drop back to 0.
  const attachPromptBlock = useCallback((block: HTMLDivElement) => {
    promptBlockRef.current = block;
    const observer = typeof ResizeObserver === "undefined"
      ? null
      : new ResizeObserver(measurePromptEdges);
    observer?.observe(block);
    return () => {
      observer?.disconnect();
      promptBlockRef.current = null;
      setPromptEdges({ topPx: 0, bottomPx: 0 });
    };
  }, [measurePromptEdges, setPromptEdges]);

  const titleId = useId();

  if (prompt === null) return null;

  return (
    <AnimatePresence>
      {/* A non-modal dialog, so useKeyboardShortcuts leaves Enter/Space to the
          overlay's controls; no aria-modal because the board stays live. */}
      <motion.div
        className={`pointer-events-none fixed inset-0 ${GAME_Z_LAYER.dialogHost}`}
        role="dialog"
        aria-labelledby={titleId}
        initial={{ opacity: 0 }}
        animate={{ opacity: 1 }}
        exit={{ opacity: 0 }}
        transition={{ duration: 0.2 }}
      >
        {/* Semi-transparent overlay (click-through so board cards remain clickable) */}
        <div className="absolute inset-0 bg-black/30" />

        {/* The instruction bar. Pinned to the top so it overlaps only the
            opponent's face-down hand (low-value space).

            One surface, two lines: the instruction, and one caption line
            holding every qualifier (slot progress, source name, the trigger's
            damage amount, "opponent's choice", the active mode label, the
            engine description). Those used to be separate pills stacked under the
            instruction, and the stack is what grew tall enough to cover the
            opponent-HUD rail and hide a seat: five rows summed past the rail
            even though every row was short. A sum of rows cannot be bounded
            without deleting a row, so they share a row instead.

            Collapsed in the focused layout, a ONE-line instruction puts the
            block bottom at 58.75px — `top` 4 + `py-1.5` 12 + one 24.75px
            instruction line + `gap-0.5` 2 + a 16px caption line — or 59.25px
            when a mana symbol lands on the caption line, since a 14px inline
            image sat on `align-[-0.125em]` grows that line box to 16.5px. The
            clamp still allows 83.50/84.00px when the instruction takes two
            lines. One line is therefore the whole geometry, and it is why BOTH
            the mode label and the slot counter qualify from the caption line
            instead of joining the instruction. The mode label was the larger
            cause: mode labels are full engine sentences, so while one shared
            this line every modal prompt measured 83.50px at every width, in
            every locale. The counter was the smaller one, and English cannot
            see it — measured with each locale's real strings, the longest
            `targeting.one.*` phrase plus the counter wraps at 390px and 360px
            in de, es and pt and fits at both without it, while en stays on one
            line at every width. Note the second line is worth removing on a
            phone even where it collides with nothing: 84px instead of 59px eats
            a quarter more of a small screen and pushes the board down, which is
            the thing the original report was actually about.

            What is left is the phrase alone, and it measures ONE line for all
            seven locales at every viewport 844px wide and up. Below that it
            depends on the frame. Multi-slot (`targeting.one.*`): one line
            at 390 and 360 in all seven, wrapping only at 320 (de, es, pt).
            Single-slot optional (`targeting.upToOne.*`) is the wider case and
            is NOT improved by any of this, because it never carried a counter
            to begin with — it requires exactly one slot and the counter
            requires more than one, so the two can never co-occur, and reading
            one as evidence about the other is how this comment previously came
            to claim the counter was not what decides the wrap. Measured, it
            wraps at 390px in es, at 360px in de/es/pt, and at 320px in every
            locale but en and it. A wrapped instruction is 83.50/84.00px again.

            THOSE WIDTHS WERE MEASURED AGAINST THE PRE-WHOLE-PHRASE STRINGS,
            when an article was interpolated onto a bare noun. Authoring each
            phrase whole changed the values, so say plainly which figures bind.
            Longest rendered phrase per locale, `one` / `upToOne`, before ->
            after: en 29/37 and fr 37/45 and it 38/45 UNCHANGED; de 45->44 and
            52->51; es 47->44 and 53->50; pt 51->43 and 55->47; pl 33->34 and
            44->49. For six locales the string is identical or SHORTER. That is
            only a statement about DIRECTION — character length is not pixel
            width, so a shorter string can still be the wider one and none of
            the widths above survives as a bound on that basis. Polish is the one
            exception, in BOTH frames: it grew, so no figure above is a bound
            for pl and only a browser re-measure can replace them. There is no
            automated check behind any of this; jsdom has no layout engine.

            The split layout offsets `--game-targeting-prompt-top` to
            4.25rem/4.75rem, so these are the focused layout's figures.

            Bounded: the instruction clamps to two lines, the caption line is
            one line with an ellipsis, and the expanded description panel is
            `max-h-24` with its own scroll.

            NOT bounded: the bar's clearance over the opponent-HUD rail. No
            literal can be written for the rail's position, because
            `gridBands.top.pct` and `.pxCap` are user-editable preferences
            (`preferencesStore.defaultFlexLayout`, and the shipped presets
            already differ — 12%/100px vs 10%/80px), and the rail itself is a
            draggable widget with a persisted per-table-size offset below that
            band. Measured rail tops, default band / layout2 band: 1024x768
            92.16 / 76.80, 1280x720 86.39 / 72.00, 1440x900 and 1920x1080 and
            390x844 100.00 / 80.00, 1024x600 72.00 / 60.00, 844x499 59.88 /
            49.89 — `useResolvedGridRows` → `band()` drops `pxCap` entirely
            below 500px of viewport height (`minmax(0,${pct}%)`), which is what
            makes that last pair so short. A 59.25px block clears all of them
            by 12.75px or more EXCEPT three cells, none of which this bar can
            fix by getting shorter:

              - layout2 at 844x499 (49.89): overlaps by 9.36px. Unreachable —
                59.25px IS the floor for a two-row bar at this type size.
              - layout2 at 1024x600 (60.00): +0.75px, and the default band at
                844x499 (59.88): +0.63px. Do NOT read these as clearances. A
                sub-2px margin is inside the variation of font metrics across
                platforms and device pixel ratios, so the honest statement is
                that the bar does not reliably clear there.
              - phone portrait under layout2 (80.00) whenever the instruction
                wraps to two lines: 84.00px overlaps by 4.00px.

            All three are tracked as issue #7699. Keeping the collapsed
            instruction to ONE line is what keeps it clear where it clears, not
            a number. */}
        <div
          ref={attachPromptBlock}
          data-targeting-prompt
          className="absolute left-0 right-0 flex flex-col items-center gap-1 px-2"
          style={{ top: "var(--game-targeting-prompt-top, 0.25rem)" }}
        >
          {/* `min(48rem, 100%)` rather than a plain `max-w-3xl`: the caption
              line does not wrap, so the bar's min-content width runs past any
              width where 48rem does not fit, and a px-only cap is then the
              size the bar settles on — it overflows its centred column instead
              of shrinking. The `100%` term is what keeps it on screen; the
              `48rem` term is the reading width. Measured at a 500px viewport:
              768px wide starting at x = -141 without the `100%` term. */}
          <div className="flex max-w-[min(48rem,100%)] flex-col items-center gap-0.5 rounded-lg bg-gray-900/90 px-4 py-1.5 shadow-lg ring-1 ring-white/10">
            {/* `leading-snug` rather than the `text-lg` default: 18px semibold
                set at 1.556 gives a 28px line box, and 1.375 gives 24.75px.
                That 3.25px is spent line spacing, not type size — the size
                that makes the instruction the loudest thing here is
                unchanged — and it is the last of it: this is the floor a label
                this size reads at. */}
            <div id={titleId} className="text-center text-lg font-semibold text-cyan-400 leading-snug line-clamp-2">
              <RichLabel text={prompt.text} />
            </div>
            {prompt.effect !== null && (
              <p className="text-center text-xs text-gray-400">{prompt.effect}</p>
            )}
            {prompt.protects !== null && (
              <p className="text-center text-xs text-gray-300">{prompt.protects}</p>
            )}
            {prompt.caption.length > 0 && (
              <div className="flex w-full items-center justify-center gap-x-2 text-xs">
                <div ref={descriptionLineRef} className="min-w-0 truncate">
                  {prompt.caption.map((entry, index) => (
                    <Fragment key={entry.kind}>
                      {index > 0 && <span aria-hidden="true" className="px-1 font-normal text-gray-500">·</span>}
                      {captionNode(entry)}
                    </Fragment>
                  ))}
                </div>
                {enginePrompt && (descriptionOverflows || descriptionExpanded) && (
                  // The visible label names the action, and `aria-label`
                  // repeats it with the description appended: without the
                  // explicit name a screen reader would hear only "show the
                  // full description" and never the text it reveals, and the
                  // visible words stay a prefix of the accessible name so
                  // speech input can still address the control. `aria-controls`
                  // is set only while expanded, because the panel it names does
                  // not exist in the collapsed state and a dangling IDREF is
                  // worse than none — `aria-expanded` alone is correct there.
                  <button
                    type="button"
                    aria-expanded={descriptionExpanded}
                    aria-controls={descriptionExpanded ? DESCRIPTION_PANEL_ID : undefined}
                    aria-label={t("targeting.descriptionDisclosure", {
                      action: descriptionToggleAction,
                      description: flattenRichLabel(enginePrompt),
                    })}
                    onClick={() => setDescriptionExpanded((expanded) => !expanded)}
                    className="pointer-events-auto flex shrink-0 items-center gap-1 whitespace-nowrap rounded-sm px-1 text-gray-300 underline-offset-2 transition hover:text-gray-100 hover:underline"
                  >
                    {/* Below `sm` the words would cost a third of the caption
                        line. The line is `truncate`, so it elides from the
                        tail, and the description sits last in the caption —
                        so what these words push off the end is the description
                        itself, the one entry this very control opens in full.
                        Spending that width to label a chevron that already
                        reads as a disclosure is the worse trade. `aria-label`
                        carries the action either way, so the icon-only state
                        is named for assistive tech. */}
                    <span className="hidden sm:inline">{descriptionToggleAction}</span>
                    <svg
                      aria-hidden="true"
                      viewBox="0 0 12 12"
                      className={`h-3 w-3 transition-transform duration-200 ${descriptionExpanded ? "rotate-180" : ""}`}
                    >
                      <path
                        d="M2.5 4.5 6 8l3.5-3.5"
                        fill="none"
                        stroke="currentColor"
                        strokeWidth="1.5"
                        strokeLinecap="round"
                        strokeLinejoin="round"
                      />
                    </svg>
                  </button>
                )}
              </div>
            )}
            {prompt.priorChoices.length > 0 && (
              <div
                role="region"
                aria-label={t("priorZoneChoices.heading")}
                tabIndex={0}
                className="pointer-events-auto max-h-[min(8rem,20dvh)] max-w-full overflow-y-auto overscroll-contain focus-visible:outline-2 focus-visible:outline-cyan-400"
              >
                <PriorZoneChoices choices={prompt.priorChoices} />
              </div>
            )}
          </div>
          {enginePrompt && descriptionExpanded && (
            // Only the scroll panels and disclosure take pointer events so
            // board clicks around them still reach the cards.
            <div
              id={DESCRIPTION_PANEL_ID}
              className="pointer-events-auto max-h-24 max-w-md overflow-y-auto rounded-md bg-gray-800/90 px-4 py-1 text-center text-xs text-gray-300 shadow"
            >
              <RichLabel text={enginePrompt} size="xs" />
            </div>
          )}
        </div>

        {/* Player targets used to be committed ONLY through the PlayerHud /
            OpponentHud seat glow. That left a player asked for a player target
            with nothing to click inside the overlay and no statement of where
            to click, so the overlay now commits them directly (the seat chrome
            stays as the second, equivalent path). Seat colour is the anchor
            that ties each control to its seat.

            Pointer events sit on each control, never on this container: it
            spans `left-0 right-0`, and with `flex-wrap` a 4-player "any
            target" prompt (four `Choose:` controls plus Cancel) wraps to
            several rows at narrow widths, so an interactive container would
            block board clicks across a strip that grows with the number of
            seats. The top block does the same. */}
        {/* Keep irreversible confirmation controls above the resting hand fan.
            The player row uses this same responsive height expression in
            GamePage, so the controls remain visible without guessing from the
            number or rotation of cards in hand. */}
        <div
          ref={actionsRef}
          data-board-choice-actions
          className="absolute inset-x-0 flex flex-wrap justify-center gap-4 px-2"
          style={{ bottom: "max(var(--game-board-choice-bottom), var(--board-choice-plate-clearance, 0px))" }}
        >
          {prompt.players.map(({ player, label, press }) => {
            const seatColor = getSeatColor(player, seatOrder);
            return (
              <button
                key={player}
                onClick={press}
                style={{ borderColor: seatColor, color: seatColor }}
                className="game-scaled-chrome pointer-events-auto rounded-lg border bg-gray-900/90 px-6 py-2 font-semibold shadow-lg transition hover:bg-gray-800"
              >
                {label}
              </button>
            );
          })}
          {prompt.cancel && (
            <button onClick={prompt.cancel.press} className={CANCEL_CLASS}>
              {prompt.cancel.label}
            </button>
          )}
          {prompt.confirm && (
            <button
              onClick={prompt.confirm.press}
              disabled={prompt.confirm.disabled}
              className={`pointer-events-auto ${confirmClass(prompt.confirm.intent)} rounded-lg px-6 py-2 font-semibold text-white shadow-lg transition disabled:cursor-not-allowed disabled:bg-slate-700 disabled:text-white/50`}
            >
              {prompt.confirm.label}
            </button>
          )}
          {prompt.keep.map(({ label, keeps, press }) => (
            <button
              key={label}
              onClick={press}
              className={`pointer-events-auto rounded-lg px-6 py-2 font-semibold text-white shadow-lg transition ${
                keeps === "all"
                  ? "bg-emerald-700 hover:bg-emerald-600"
                  : "bg-emerald-800 hover:bg-emerald-700"
              }`}
            >
              {label}
            </button>
          ))}
          {prompt.skip && (
            <button
              onClick={prompt.skip.press}
              className="pointer-events-auto rounded-lg bg-amber-700 px-6 py-2 font-semibold text-white shadow-lg transition hover:bg-amber-600"
            >
              {prompt.skip.label}
            </button>
          )}
        </div>
      </motion.div>
    </AnimatePresence>
  );
}

function confirmClass(intent: BoardChoiceIntent): string {
  switch (intent) {
    case "sacrifice":
      return "bg-red-700 hover:bg-red-600";
    case "tap":
      return "bg-emerald-700 hover:bg-emerald-600";
    case "untap":
      return "bg-emerald-700 hover:bg-emerald-600";
    case "blight":
      return "bg-purple-700 hover:bg-purple-600";
    case "ringBearer":
      return "bg-amber-700 hover:bg-amber-600";
    case "return":
    case "exile":
    case "crew":
    case "saddle":
    case "station":
    case "keep":
      return "bg-sky-700 hover:bg-sky-600";
  }
}

