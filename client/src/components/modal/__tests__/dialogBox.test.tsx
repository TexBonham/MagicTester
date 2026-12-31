import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { motion } from "framer-motion";
import { useRef, useState, type ReactNode } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { useGameStore } from "../../../stores/gameStore.ts";
import { useUiStore } from "../../../stores/uiStore.ts";
import { buildGameObject, buildObjectMap } from "../../../test/factories/gameObjectFactory.ts";
import { buildGameState } from "../../../test/factories/gameStateFactory.ts";
import { AttachmentFan } from "../../board/AttachmentFan.tsx";
import { ChoiceModal } from "../ChoiceModal.tsx";
import { ChoiceHeaderConfirm, ChoiceOverlay, ScrollableCardStrip } from "../ChoiceOverlay.tsx";
import { DialogHost } from "../DialogHost.tsx";
import { DialogShell } from "../DialogShell.tsx";
import { PromptStrip, PromptTitle } from "../PromptStrip.tsx";
import { DIALOG_BOX_CARDS, DialogSurfaceCtx, type DialogSurface } from "../dialogSurface.ts";
import { ReorderCardItem } from "../reorder/ReorderCardItem.tsx";
import { ReorderableCardStrip } from "../reorder/ReorderableCardStrip.tsx";
import { moveReorderItem } from "../reorder/useReorderList.ts";

function inBox(children: ReactNode) {
  return render(<DialogSurfaceCtx value="box"><DialogHost>{children}</DialogHost></DialogSurfaceCtx>);
}

/** The element that scrolls around `element`, if any. */
const scroller = (element: Element) => element.closest(".overflow-y-auto");

/** The pieces that prompts are made of, drawn in a box (`DialogSurfaceCtx`). */
describe("prompts in a box", () => {
  afterEach(() => {
    cleanup();
    act(() => {
      useUiStore.setState({ attachmentFanHostId: null });
      useGameStore.getState().reset();
    });
  });

  const Entering = () => <motion.p initial={{ opacity: 0, y: 60 }} animate={{ opacity: 1, y: 0 }}>Choose</motion.p>;
  it.each([
    ["a dialog", <DialogShell key="dialog" title="Pay"><Entering /></DialogShell>],
    ["a card choice", <ChoiceOverlay key="choice" title="Pay"><Entering /></ChoiceOverlay>],
    ["a strip", <PromptStrip key="strip" stripClassName="" panelClassName=""><Entering /></PromptStrip>],
  ])("the host draws them in place, and what enters in %s stands there at once", (_, prompt) => {
    const { container } = inBox(prompt);

    const entering = screen.getByText("Choose");
    expect(container.firstElementChild).toHaveAttribute("data-dialog-surface", "box");
    expect(container.firstElementChild).toContainElement(entering);
    expect(entering.style.opacity).toBe("1");
    expect(entering.style.transform).toBe("none");
    expect(screen.queryAllByRole("button")).toEqual([]);
  });

  it("the host keeps its prompts, and what was entered in them, when it moves between the board and a box", () => {
    function Amount() {
      const [amount, setAmount] = useState(0);
      return <DialogShell title="Pay"><button onClick={() => setAmount(amount + 1)}>{`Pay ${amount}`}</button></DialogShell>;
    }
    const page = (surface: DialogSurface) => (
      <DialogSurfaceCtx value={surface}><DialogHost><Amount /></DialogHost></DialogSurfaceCtx>
    );
    const { rerender } = render(page("overlay"));
    fireEvent.click(screen.getByRole("button", { name: "Pay 0" }));

    rerender(page("box"));
    expect(document.querySelector("[data-dialog-surface='box']")).toContainElement(screen.getByRole("button", { name: "Pay 1" }));
    fireEvent.click(screen.getByRole("button", { name: "Pay 1" }));

    rerender(page("overlay"));
    expect(document.querySelector("[data-dialog-surface]")).toBeNull();
    expect(screen.getByRole("button", { name: "Pay 2" })).toBeInTheDocument();
  });

  describe("DialogShell", () => {
    it("keeps title and actions in view and scrolls what lies between them", () => {
      inBox(<DialogShell title="Pay" subtitle="Tap lands" footer={<button>Done</button>}>Body</DialogShell>);

      const dialog = screen.getByRole("dialog", { name: "Pay" });
      const body = scroller(screen.getByText("Body"));
      expect(body).not.toBeNull();
      expect(dialog).toContainElement(body as HTMLElement);
      expect(body).not.toContainElement(screen.getByText("Tap lands"));
      expect(body).not.toContainElement(screen.getByRole("button", { name: "Done" }));
    });

    it("shows where its body goes on, so that no answer below its edge is missed", () => {
      inBox(<DialogShell title="Choose 2">Body</DialogShell>);
      const body = scroller(screen.getByText("Body"))!;
      const fades = Array.from(body.parentElement!.querySelectorAll("[aria-hidden]"));
      const shown = () => fades.map((fade) => fade.classList.contains("opacity-100"));
      expect(shown()).toEqual([false, false]);

      Object.defineProperties(body, { clientHeight: { value: 200 }, scrollHeight: { value: 260 } });
      fireEvent.scroll(body);
      expect(shown()).toEqual([false, true]);
      body.scrollTop = 60;
      fireEvent.scroll(body);
      expect(shown()).toEqual([true, false]);
    });

    it("closes with Escape and its close button, if it can be closed", () => {
      const onClose = vi.fn();
      const { unmount } = inBox(<DialogShell title="Pay" onClose={onClose}>Body</DialogShell>);
      fireEvent.keyDown(window, { key: "Escape" });
      fireEvent.click(screen.getByRole("button", { name: "Close" }));
      expect(onClose).toHaveBeenCalledTimes(2);

      unmount();
      inBox(<DialogShell title="Pay">Body</DialogShell>);
      expect(screen.queryByRole("button")).toBeNull();
    });

    it("holds the focus of a trapped dialog and gives it back", async () => {
      function Chooser() {
        const opener = useRef<HTMLButtonElement>(null);
        const first = useRef<HTMLButtonElement>(null);
        const [open, setOpen] = useState(true);
        return (
          <>
            <button ref={opener}>Opener</button>
            {open && (
              <DialogShell title="Abilities" trapFocus initialFocusRef={first} returnFocusRef={opener} onClose={() => setOpen(false)}>
                <button ref={first}>First</button>
                <button>Last</button>
              </DialogShell>
            )}
          </>
        );
      }
      inBox(<Chooser />);
      const dialog = screen.getByRole("dialog");
      expect(dialog).toHaveAttribute("data-trapped-dialog");
      await waitFor(() => expect(screen.getByRole("button", { name: "First" })).toHaveFocus());

      fireEvent.keyDown(screen.getByRole("button", { name: "First" }), { key: "Escape" });
      expect(screen.queryByRole("dialog")).toBeNull();
      await waitFor(() => expect(screen.getByRole("button", { name: "Opener" })).toHaveFocus());
    });
  });

  it("a choice with a card beside its options has one column", () => {
    inBox(
      <ChoiceModal title="Pay?" layout="columns" previewContent={<p>Card</p>} options={[{ id: "yes", label: "Yes" }]} onChoose={vi.fn()} />,
    );
    expect(screen.getByText("Card")).toBeInTheDocument();
    expect(document.querySelector(".grid-cols-2")).toBeNull();
  });

  describe("ChoiceOverlay", () => {
    it("puts the actions of a one-line header under the cards", () => {
      inBox(
        <ChoiceOverlay title="Discard a card" headerActions={<ChoiceHeaderConfirm onClick={vi.fn()} label="Discard" />}>
          <p>Cards</p>
        </ChoiceOverlay>,
      );

      const dialog = screen.getByRole("dialog", { name: "Discard a card" });
      const confirm = within(dialog).getByRole("button", { name: "Discard" });
      expect(screen.getByText("Cards").compareDocumentPosition(confirm)).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
      expect(scroller(screen.getByText("Cards"))).not.toContainElement(confirm);
    });

    it("sets a card strip in rows", () => {
      inBox(<ScrollableCardStrip><button>Forest</button></ScrollableCardStrip>);
      expect(screen.getByRole("button", { name: "Forest" }).parentElement).toHaveClass(...DIALOG_BOX_CARDS.split(" "));
    });
  });

  it("the cards of an order stand in rows, and their buttons move them", () => {
    function Order() {
      const [order, setOrder] = useState([1, 2]);
      return (
        <ReorderableCardStrip order={order} onReorder={setOrder}>
          {order.map((id, index) => (
            <ReorderCardItem
              key={id}
              id={id}
              index={index}
              cardName={`Card ${id}`}
              canMove={(_from, to) => to >= 0 && to < order.length}
              move={(from, to) => setOrder(moveReorderItem(order, from, to))}
            >
              <span>{`Card ${id}`}</span>
            </ReorderCardItem>
          ))}
        </ReorderableCardStrip>
      );
    }
    const { container } = inBox(<Order />);
    expect(container.querySelector(".dialog-box-card-rows")).not.toBeNull();
    const names = () => screen.getAllByText(/^Card \d$/).map((card) => card.textContent);
    expect(names()).toEqual(["Card 1", "Card 2"]);
    fireEvent.click(screen.getByRole("button", { name: "Move Card 1 at position 1 later" }));
    expect(names()).toEqual(["Card 2", "Card 1"]);
  });

  it("a prompt from the bottom of the board brings its title and no panel of its own", () => {
    inBox(
      <PromptStrip stripClassName="fixed bottom-0" panelClassName="panel">
        <PromptTitle>Choose X</PromptTitle>
      </PromptStrip>,
    );
    // A dialog, so that the page's shortcuts leave Enter and Space on its answers alone.
    expect(within(screen.getByRole("dialog", { name: "Choose X" })).getByRole("heading", { name: "Choose X", level: 2 })).toBeInTheDocument();
    expect(document.querySelector(".fixed, .panel")).toBeNull();
  });

  it("the fan of attached cards stays away", () => {
    const host = buildGameObject({ id: 1, name: "Forest", zone: "Battlefield", attachments: [2] });
    const aura = buildGameObject({ id: 2, name: "Wild Growth", zone: "Battlefield", attached_to: { type: "Object", data: 1 } });
    act(() => {
      useGameStore.setState({ gameState: buildGameState({ objects: buildObjectMap(host, aura), battlefield: [1, 2] }) });
      useUiStore.setState({ attachmentFanHostId: 1 });
    });
    inBox(<AttachmentFan />);
    // Only the empty place of the engine's prompts is there, and that hides the box.
    expect(document.querySelector("[data-dialog-surface]")).not.toBeNull();
    expect(document.querySelector("[data-dialog-surface] > * > *")).toBeNull();
  });
});
