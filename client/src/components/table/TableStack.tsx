import { memo } from "react";
import { useTranslation } from "react-i18next";

import { useDisplayStack, type DisplayStackEntry } from "../../game/decision/useDisplayStack.ts";
import { dispatchAction } from "../../game/dispatch.ts";
import { useInspectHoverProps } from "../../hooks/useInspectHoverProps.ts";
import { usePlayerId } from "../../hooks/usePlayerId.ts";
import { RichLabel } from "../mana/RichLabel.tsx";
import { useNameList } from "./cardNames.ts";
import { useSeatNames, useTargetedName } from "./seatNames.ts";
import { EDGE, FOCUS_RING } from "./tableTheme.ts";

/**
 * What waits to resolve, the next one first. While it holds something it stays in sight, at least the entry on top, and
 * scrolls when a prompt or a long list leaves it little room. Empty, it makes room for a large prompt. While the engine
 * doesn't answer, no target can be chosen here.
 */
export const TableStack = memo(function TableStack({ connectionLost }: { connectionLost: boolean }) {
  const { t } = useTranslation("game");
  const stack = useDisplayStack();
  const empty = stack.length === 0;
  return (
    <div inert={connectionLost} className={empty ? "table-room basis-[106px] shrink-1000" : "flex max-h-60 min-h-[110px] shrink-1000 flex-col table-low:min-h-[74px]"}>
      <section
        aria-label={t("solo.table.sections.stack")}
        data-testid="stack-panel"
        className={`flex min-h-0 flex-col gap-2 rounded-md bg-table-panel px-3.5 py-3 ${
          empty ? "table-room-panel" : "table-low:flex-row table-low:gap-3 table-low:py-2"
        }`}
      >
        <h2 className="flex-none font-semibold">{t("solo.table.sections.stack")}</h2>
        {empty ? <p className="text-table-quiet">{t("solo.table.empty")}</p> : <Entries stack={stack} />}
      </section>
    </div>
  );
});

function Entries({ stack }: { stack: readonly DisplayStackEntry[] }) {
  const hoverProps = useInspectHoverProps();
  return (
    <ol className="thin-scrollbar flex min-h-0 min-w-0 flex-1 flex-col gap-1.5 overflow-y-auto">
      {stack.map((entry) => (
        <li
          key={entry.id}
          {...hoverProps(entry.sourceId, entry.id)}
          data-stack-entry={entry.id}
          data-grouped-ids={entry.memberIds.length > 1 ? entry.memberIds.join(" ") : undefined}
        >
          <Entry entry={entry} />
        </li>
      ))}
    </ol>
  );
}

function Entry({ entry: { name, memberIds, controller, kind, targets, targetRefs, paid, modes, choice } }: { entry: DisplayStackEntry }) {
  const { t } = useTranslation("game");
  const me = usePlayerId();
  const nameOf = useSeatNames();
  const targetName = useTargetedName();
  const list = useNameList();

  const aimedAt = targets.map((target, index) => {
    const ref = targetRefs[index];
    return "Player" in ref ? targetName(ref.Player) : target;
  });
  const title = memberIds.length > 1 ? t("solo.table.pile", { name, count: memberIds.length }) : name;
  const by = [nameOf(controller), kind.type === "Ability" && kind.label, ...paid].filter(Boolean).join(", ");
  const line = aimedAt.length > 0 ? t("solo.table.stackTargets", { name: by, targets: list(aimedAt) }) : by;
  const description = kind.type === "Ability" ? kind.description : undefined;
  const words = (
    <>
      <strong className="font-semibold">{title}</strong>
      <span className="block text-table-entry-ink">{line}</span>
      {modes.map((mode, index) => <span key={index} className="block text-[13px]"><RichLabel text={mode} size="xs" /></span>)}
      {description && <span title={description} className="line-clamp-3 text-[13px]"><RichLabel text={description} size="xs" /></span>}
    </>
  );
  // Blue is what an opponent does. The line says so too.
  const look = `block w-full rounded-[5px] border px-[11px] py-[9px] text-left [overflow-wrap:anywhere] ${controller === me ? "border-table-outline bg-table-step" : "bg-table-entry"}`;
  const edge = controller === me ? undefined : EDGE.aimed;
  if (choice === null) return <div className={look} style={{ borderColor: edge }}>{words}</div>;
  return (
    <button
      type="button"
      aria-label={[title, line, ...modes, t("solo.table.canBeChosen")].join(", ")}
      onClick={() => void dispatchAction({ type: "ChooseTarget", data: { target: { Object: choice } } })}
      className={`${look} cursor-pointer hover:brightness-110 ${FOCUS_RING}`}
      style={{ borderColor: EDGE.aimed }}
    >
      {words}
      <span className="block font-semibold" style={{ color: EDGE.aimed }}>{t("solo.table.canBeChosen")}</span>
    </button>
  );
}
