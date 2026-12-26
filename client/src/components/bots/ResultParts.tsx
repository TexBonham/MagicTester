import { useId, type ReactNode } from "react";

import { menuButtonClass } from "../menu/buttonStyles";

/** One block of the results under its heading. */
export function ResultSection({ title, note, children }: { title: string; note?: string; children: ReactNode }) {
  const headingId = useId();
  return (
    <section aria-labelledby={headingId} className="surface-card flex min-w-0 flex-col gap-3 rounded-[10px] border border-white/10 px-4 py-4">
      <div>
        <h3 id={headingId} className="text-base font-semibold text-white">{title}</h3>
        {note && <p className="mt-1 text-xs leading-5 text-slate-400">{note}</p>}
      </div>
      {children}
    </section>
  );
}

/** A number with its name above and what belongs to it below. */
export function ResultTile({ label, value, children }: { label: string; value: string; children?: ReactNode }) {
  return (
    <div role="group" aria-label={label} className="surface-card flex min-w-0 flex-col gap-1 rounded-[10px] border border-white/10 px-4 py-3">
      <span aria-hidden="true" className="text-xs leading-5 text-slate-400">{label}</span>
      <span className="text-xl font-semibold break-words text-white sm:text-2xl">{value}</span>
      {children && <span className="flex flex-col text-xs leading-5 break-words text-slate-300">{children}</span>}
    </div>
  );
}

/** Shows more of a list or a table, or less of it again. */
export function MoreButton({ children, expanded, onClick }: { children: ReactNode; expanded?: boolean; onClick: () => void }) {
  return (
    <button
      type="button"
      aria-expanded={expanded}
      onClick={onClick}
      className={menuButtonClass({ tone: "neutral", size: "xs", className: "self-start" })}
    >
      {children}
    </button>
  );
}

interface ChoiceProps<T extends string> {
  label: string;
  options: readonly { value: T; text: ReactNode; disabled?: boolean }[];
  chosen: T;
  onChoose: (value: T) => void;
}

/** A few choices beside each other, of which one holds. */
export function Choice<T extends string>({ label, options, chosen, onChoose }: ChoiceProps<T>) {
  return (
    <div role="radiogroup" aria-label={label} className="flex flex-wrap gap-1 self-start rounded-[10px] border border-gray-700 bg-gray-950/70 p-1">
      {options.map(({ value, text, disabled = false }) => (
        <button
          key={value}
          type="button"
          role="radio"
          aria-checked={chosen === value}
          disabled={disabled}
          onClick={() => onChoose(value)}
          className={`min-h-8 rounded-[7px] px-3 py-1.5 text-xs font-medium transition-colors disabled:opacity-40 ${
            chosen === value ? "bg-indigo-600 text-white" : "bg-gray-800 text-gray-300 enabled:hover:bg-gray-700 enabled:hover:text-white"
          }`}
        >
          {text}
        </button>
      ))}
    </div>
  );
}
