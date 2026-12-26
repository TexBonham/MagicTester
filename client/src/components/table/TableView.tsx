import "./tableFonts.ts";

import {
  useCallback, useEffect, useLayoutEffect, useMemo, useState, type CSSProperties, type KeyboardEvent, type MouseEvent, type ReactNode,
  type SyntheticEvent,
} from "react";
import { useTranslation } from "react-i18next";

import { usePerspectivePlayerId } from "../../hooks/usePlayerId.ts";
import { keepActivationKeysLocal } from "../../hooks/useKeyboardShortcuts.ts";
import { useGameStore } from "../../stores/gameStore.ts";
import { usePreferencesStore } from "../../stores/preferencesStore.ts";
import { useUiStore } from "../../stores/uiStore.ts";
import { observeViewportSize } from "../../utils/screenScale.ts";
import { getAllOpponentIds } from "../../viewmodel/gameStateView.ts";
import { DecisionBox } from "./DecisionBox.tsx";
import { OpponentLines } from "./OpponentLines.tsx";
import { QuestionGuard } from "./QuestionGuard.tsx";
import { TableBoard } from "./TableBoard.tsx";
import { TableLog } from "./TableLog.tsx";
import { TablePreview } from "./TablePreview.tsx";
import { TableStack } from "./TableStack.tsx";
import { TurnBar } from "./TurnBar.tsx";
import { YourHand } from "./YourHand.tsx";
import { YourLine } from "./YourLine.tsx";
import { YourRows } from "./YourRows.tsx";
import type { ViewZone } from "./ZoneButton.tsx";
import { usePublishSeatNames } from "./seatNames.ts";
import {
  HINT_LINE, LAND_WIDTH, SIDE_GAP, SIDE_WIDTH, TILE_INSIDE, TILE_WIDTH, ZONE_WIDTH, rowsMinimum, rowsWidth, tilePicture,
  tableSizes, type RowContent, type TableRoom, type TableSizes,
} from "./tableDensity.ts";

interface TableViewProps {
  /** Where the page draws its prompts, for the decision box. */
  prompts?: ReactNode;
  /** The game menu, drawn in place, for the line of tools at the end of the decision box. */
  menu?: ReactNode;
  /** For a replay, in which there is nothing to decide: what moves it on, in the place of the decision box. */
  replayControls?: ReactNode;
  onViewZone: ViewZone;
  /** The engine doesn't answer: nothing can be played, and only the menus take input. */
  connectionLost?: boolean;
  /** Room for a banner at the top of the page, in px. */
  bannerHeight?: number;
}

/** Until the rows have said what they hold: four rows, each on one line. */
const EMPTY_ROWS: readonly RowContent[] = [0, 0, 0, 0];
const NO_ROWS: readonly RowContent[] = [];

/**
 * A solo game as a table: the opponents as lines, the player's cards in fixed rows, and beside them the card that is
 * pointed at, the decision, the stack and the log, always in the same place. GamePage draws it in place of the classic
 * board, never along with it.
 */
export function TableView({ prompts, menu, replayControls, onViewZone, connectionLost = false, bannerHeight = 0 }: TableViewProps) {
  const { t } = useTranslation("game");
  useClassicBoardAtRest();
  usePublishSeatNames();
  const loaded = useGameStore((s) => s.gameState !== null);
  const viewer = usePerspectivePlayerId();
  const opponents = useGameStore((s) => getAllOpponentIds(s.gameState, viewer).length);
  const room = useWindowRoom();
  const [ownRows, setOwnRows] = useRowContents(EMPTY_ROWS);
  const [openRows, setOpenRows] = useRowContents(NO_ROWS);
  const sizes = useMemo(
    () => tableSizes({ ...room, height: room.height - bannerHeight }, [...ownRows, ...openRows], opponents),
    [bannerHeight, openRows, opponents, ownRows, room],
  );
  return (
    <div
      data-testid="table-view"
      data-density={sizes.density}
      data-tile-picture={tilePicture(sizes)}
      onKeyDown={keepPressLocal}
      onMouseDown={giveNoFocus}
      style={cssSizes(sizes, room, bannerHeight)}
      className="flex h-full w-full overflow-hidden bg-table-page font-table text-sm/[1.35] text-table-ink"
    >
      <TableBoard>
        <main inert={connectionLost} className="flex min-w-0 flex-1 flex-col gap-(--table-gap)">
          {loaded ? (
            <>
              <OpponentLines onViewZone={onViewZone} onOpenPiles={setOpenRows} />
              <TurnBar />
              <YourRows onPiles={setOwnRows} />
              <YourLine onViewZone={onViewZone} />
              <YourHand />
            </>
          ) : <p className="m-auto text-table-quiet">{t("board.waitingForGame")}</p>}
        </main>
        <aside
          aria-label={t("solo.table.sections.side")}
          className="flex min-h-0 flex-none flex-col gap-2.5"
          style={{ width: SIDE_WIDTH }}
        >
          <TablePreview density={sizes.density} />
          {replayControls}
          <QuestionGuard>
            {!replayControls && <DecisionBox prompts={prompts} menu={menu} connectionLost={connectionLost} />}
            <TableStack connectionLost={connectionLost} />
          </QuestionGuard>
          <TableLog />
        </aside>
      </TableBoard>
    </div>
  );
}

/** What the classic board does on its own must not go on while it isn't on screen. */
function useClassicBoardAtRest(): void {
  const stopAnimations = usePreferencesStore((s) => s.stopAnimations);
  const resumeAnimations = usePreferencesStore((s) => s.resumeAnimations);
  const flexEditMode = useUiStore((s) => s.flexEditMode);
  useLayoutEffect(() => {
    stopAnimations();
    // The log beside the classic board: closed without being remembered. That board opens it again as the player likes.
    useUiStore.getState().setLogPanelOpen(false);
    return resumeAnimations;
  }, [resumeAnimations, stopAnimations]);
  // Its layout can be edited only there, whichever key or button asks for it.
  useEffect(() => {
    if (flexEditMode) useUiStore.getState().setFlexEditMode(false);
  }, [flexEditMode]);
}

function useWindowRoom(): TableRoom {
  const [room, setRoom] = useState<TableRoom>(() => ({ width: window.innerWidth, height: window.innerHeight }));
  useEffect(() => observeViewportSize(() => setRoom((before) =>
    before.width === window.innerWidth && before.height === window.innerHeight
      ? before
      : { width: window.innerWidth, height: window.innerHeight })), []);
  return room;
}

/** What the rows hold, which stays the same object for as long as it is the same. */
function useRowContents(initial: readonly RowContent[]): [readonly RowContent[], (rows: readonly RowContent[]) => void] {
  const [rows, setRows] = useState(initial);
  const put = useCallback((next: readonly RowContent[]) =>
    setRows((before) => (JSON.stringify(before) === JSON.stringify(next) ? before : next)), []);
  return [rows, put];
}

function cssSizes(sizes: TableSizes, room: TableRoom, bannerHeight: number): CSSProperties {
  const px = (value: number) => `${value}px`;
  return {
    padding: `${sizes.page + bannerHeight}px ${sizes.page}px ${sizes.page}px`,
    gap: SIDE_GAP,
    "--table-line": px(sizes.line),
    "--table-line-gap": px(sizes.lineGap),
    "--table-gap": px(sizes.gap),
    "--table-hand": px(sizes.hand),
    "--table-tile": px(sizes.tile),
    "--table-tile-width": px(TILE_WIDTH),
    "--table-land-width": px(LAND_WIDTH),
    "--table-zone-width": px(ZONE_WIDTH),
    "--table-tile-gap": px(sizes.tileGap),
    "--table-row-pad": px(sizes.rowPad),
    "--table-row-gap": px(sizes.rowGap),
    "--table-rows-width": px(rowsWidth(room.width, sizes.page)),
    "--table-rows-min": px(rowsMinimum(sizes)),
    "--table-hint-line": px(HINT_LINE),
    "--table-tile-top": px(TILE_INSIDE[sizes.density].top),
    "--table-tile-name": px(TILE_INSIDE[sizes.density].name),
    "--table-tile-foot": px(TILE_INSIDE[sizes.density].foot),
  } as CSSProperties;
}

/** Whether an event comes from a button of the table. React passes on those of a dialog too that was opened from here
 *  and is drawn elsewhere on the page: they are the dialog's own. */
function isFromOwnButton({ currentTarget, target }: SyntheticEvent<HTMLElement>): boolean {
  return target instanceof Element && currentTarget.contains(target) && target.closest("button") !== null;
}

/** Enter and Space on a button press that button, once for as long as the key is held, and don't also pass or end the
 *  turn. */
function keepPressLocal(event: KeyboardEvent<HTMLElement>): void {
  if (!isFromOwnButton(event)) return;
  keepActivationKeysLocal(event);
  if (event.repeat && event.key === "Enter") event.preventDefault();
}

/** A click with the mouse gives no button the focus: the next Space passes, and doesn't press a button again. */
function giveNoFocus(event: MouseEvent<HTMLElement>): void {
  if (!isFromOwnButton(event)) return;
  event.preventDefault();
  if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
}
