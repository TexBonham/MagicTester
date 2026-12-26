/**
 * What an answer costs that is paid for with the last life. A `span`, so that it can stand in
 * the button that gives the answer. Renders nothing without a text (`useLastLifeWarning`).
 */
export function LastLifeWarning({ text, id }: { text: string | undefined; id?: string }) {
  if (!text) return null;
  return (
    <span id={id} data-last-life-warning="" className="mt-1 block text-sm font-semibold text-amber-300">
      {text}
    </span>
  );
}
