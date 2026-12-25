import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";

import { useActionDecision, type ActionDecision } from "../../game/decision/useActionDecision.ts";
import { useDisplayStack, type DisplayStackEntry } from "../../game/decision/useDisplayStack.ts";
import { usePlayerId } from "../../hooks/usePlayerId.ts";
import { useGameStore } from "../../stores/gameStore.ts";
import { usePromptOpen } from "../modal/DialogHost.tsx";
import { AttackDecision } from "./AttackDecision.tsx";
import { BlockDecision } from "./BlockDecision.tsx";
import { BoxTools } from "./BoxTools.tsx";
import { BOX_LOOK, DecisionCard, type BoxTone } from "./DecisionCard.tsx";
import { PassingDecision, PriorityDecision, WaitingDecision } from "./PriorityDecision.tsx";
import { RevealedCards } from "./RevealedCards.tsx";
import { useUndo } from "./useUndo.ts";

export interface DecisionBoxProps {
  /** Where the page draws its prompts: a dialog, a payment, a target to choose. Empty while none is open. */
  prompts: ReactNode;
  /** The game menu's button, for the line of tools. */
  menu: ReactNode;
  /** The engine doesn't answer: nothing can be decided. The menus stay in reach. */
  connectionLost: boolean;
}

/**
 * What the game asks now, always in the same place: an open prompt, or else the attack, the blocks, or whether the game
 * goes on. It is as high as it needs to be, and takes the room from the log and then from the stack (`TableView`).
 */
export function DecisionBox({ prompts, menu, connectionLost }: DecisionBoxProps) {
  const { t } = useTranslation("game");
  // Mounted at every moment, also behind a prompt: it keeps the attack and the blocks.
  const decision = useActionDecision();
  const promptOpen = usePromptOpen();
  const loaded = useGameStore((s) => s.gameState !== null);
  const me = usePlayerId();
  const entries = useDisplayStack();
  const stackLength = useGameStore((s) => s.gameState?.stack.length ?? 0);
  const top = decision.type === "priority" && decision.window === "stack" ? entries.at(0) : undefined;
  const undo = useUndo();

  const tone = promptOpen ? "plain" : toneOf(decision, top, me);
  const undoBesideResolve = !promptOpen && top !== undefined && decision.type === "priority"
    && decision.passing === null && decision.turn?.action !== "stopPassing";
  const resolveAll = !promptOpen && stackLength > 1 && (decision.type === "priority" || decision.type === "waiting")
    ? decision.resolveAll : null;
  const { className, edge } = BOX_LOOK[tone];
  return (
    <section
      aria-label={t("solo.table.sections.decision")}
      className={`flex min-h-0 flex-initial flex-col gap-3 rounded-md border-2 p-3.5 ${className}`}
      style={{ borderColor: edge }}
    >
      <div inert={connectionLost} className="contents">
        {prompts}
        {!promptOpen && loaded && (
          <>
            <Decision decision={decision} top={top} undo={undoBesideResolve ? undo : null} />
            <RevealedCards />
          </>
        )}
      </div>
      <BoxTools
        undo={undoBesideResolve ? null : undo}
        resolveAll={resolveAll}
        menu={menu}
        connectionLost={connectionLost}
      />
    </section>
  );
}

function Decision({ decision, top, undo }: {
  decision: ActionDecision;
  top: DisplayStackEntry | undefined;
  undo: ReturnType<typeof useUndo>;
}) {
  const { t } = useTranslation("game");
  // Whatever was going on, as a turn that was being passed.
  const over = useGameStore((s) => s.waitingFor?.type === "GameOver");
  if (over) return <DecisionCard title={t("solo.table.decide.gameOver")} />;
  switch (decision.type) {
    case "attack":
      return <AttackDecision decision={decision} />;
    case "block":
      return <BlockDecision decision={decision} />;
    case "priority":
      return <PriorityDecision decision={decision} top={top} undo={undo} />;
    case "passing":
      return <PassingDecision request={decision.request} />;
    case "waiting":
      return <WaitingDecision decision={decision} />;
  }
}

function toneOf(decision: ActionDecision, top: DisplayStackEntry | undefined, me: number): BoxTone {
  if (decision.type === "attack" || decision.type === "block") return "attack";
  return top && top.controller !== me ? "aimed" : "plain";
}
