import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { useRef } from "react";
import { afterEach, describe, expect, it } from "vitest";

import { ScrollHints } from "../ScrollHints";

function Area({ axis }: { axis: "x" | "y" }) {
  const area = useRef<HTMLDivElement>(null);
  return (
    <div>
      <div ref={area} data-testid="area" />
      <ScrollHints area={area} axis={axis} before={{ text: "Can attack", label: "Show Can attack" }} after={{ text: "Lands", label: "Show Lands" }} />
    </div>
  );
}
/** Gives the area a size and a content that no test DOM lays out. */
function measure(sizes: Partial<Record<"clientHeight" | "scrollHeight" | "scrollTop" | "clientWidth" | "scrollWidth" | "scrollLeft", number>>) {
  const area = screen.getByTestId("area");
  for (const [name, value] of Object.entries(sizes)) Object.defineProperty(area, name, { configurable: true, writable: true, value });
  act(() => { fireEvent.scroll(area); });
  return area;
}
const hints = () => screen.queryAllByRole("button").map((button) => button.getAttribute("aria-label"));

afterEach(cleanup);

describe("what lies outside a scrolled area", () => {
  it("is not announced while everything is in sight", () => {
    render(<Area axis="y" />);
    measure({ clientHeight: 400, scrollHeight: 400, scrollTop: 0 });

    expect(hints()).toEqual([]);
  });

  it("is announced at the edge behind which it lies", () => {
    render(<Area axis="y" />);

    measure({ clientHeight: 400, scrollHeight: 600, scrollTop: 0 });
    expect(hints()).toEqual(["Show Lands"]);
    measure({ scrollTop: 100 });
    expect(hints()).toEqual(["Show Can attack", "Show Lands"]);
    measure({ scrollTop: 200 });
    expect(hints()).toEqual(["Show Can attack"]);
  });

  it("comes into sight with a click", () => {
    render(<Area axis="y" />);
    const area = measure({ clientHeight: 400, scrollHeight: 600, scrollTop: 0 });

    fireEvent.click(screen.getByRole("button", { name: "Show Lands" }));

    expect(area.scrollTop).toBe(600);
  });

  it("is not announced where its own line is all that would hide something", () => {
    render(<Area axis="y" />);
    measure({ clientHeight: 400, scrollHeight: 600, scrollTop: 0 });
    Object.defineProperty(screen.getByRole("button", { name: "Show Lands" }).parentElement!, "offsetHeight", { configurable: true, value: 28 });

    measure({ clientHeight: 372, scrollHeight: 402, scrollTop: 0 });
    expect(hints()).toEqual(["Show Lands"]);
    measure({ scrollHeight: 400 });
    expect(hints()).toEqual([]);
  });

  it("goes on by a page where there is more to the side", () => {
    render(<Area axis="x" />);
    const area = measure({ clientWidth: 1000, scrollWidth: 2600, scrollLeft: 0 });

    fireEvent.click(screen.getByRole("button", { name: "Show Lands" }));

    expect(area.scrollLeft).toBe(870);
  });

  it("goes the right way in an area that is narrower than a card too", () => {
    render(<Area axis="x" />);
    const area = measure({ clientWidth: 100, scrollWidth: 600, scrollLeft: 0 });

    fireEvent.click(screen.getByRole("button", { name: "Show Lands" }));

    expect(area.scrollLeft).toBe(50);
  });
});
