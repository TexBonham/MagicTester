/** A button of a decision. While `disabled` it is shown, but a press must not reach `press`. */
export interface DecisionButton {
  label: string;
  disabled: boolean;
  press: () => void;
}

export function decisionButton(label: string, press: () => void, disabled = false): DecisionButton {
  return { label, disabled, press };
}
