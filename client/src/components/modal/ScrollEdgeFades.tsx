import type { ScrollEdges } from "./useScrollEdges.ts";

/**
 * Fades over a scroller's top and bottom edges while it can scroll that way,
 * the bottom one with a chevron. Place it after the scroller, inside a
 * `relative` wrapper the scroller fills.
 */
export function ScrollEdgeFades({ canScrollUp, canScrollDown }: ScrollEdges) {
  return (
    <>
      <div
        aria-hidden
        className={`pointer-events-none absolute inset-x-0 top-0 h-8 bg-gradient-to-b from-[#0b1020] in-dialog-box:from-(--dialog-box-ground) to-transparent transition-opacity duration-150 ${
          canScrollUp ? "opacity-100" : "opacity-0"
        }`}
      />
      <div
        aria-hidden
        className={`pointer-events-none absolute inset-x-0 bottom-0 flex h-12 items-end justify-center bg-gradient-to-t from-[#0b1020] in-dialog-box:from-(--dialog-box-ground) to-transparent pb-1 transition-opacity duration-150 ${
          canScrollDown ? "opacity-100" : "opacity-0"
        }`}
      >
        <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 20 20" fill="currentColor" className="h-5 w-5 text-white/70">
          <path fillRule="evenodd" d="M5.22 8.22a.75.75 0 0 1 1.06 0L10 11.94l3.72-3.72a.75.75 0 1 1 1.06 1.06l-4.25 4.25a.75.75 0 0 1-1.06 0L5.22 9.28a.75.75 0 0 1 0-1.06Z" clipRule="evenodd" />
        </svg>
      </div>
    </>
  );
}
