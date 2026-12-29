/**
 * What a player tells the bot about a deck. The types mirror `crates/phase-ai/src/game_plan.rs`. A plan is kept with
 * its deck in the browser and handed to the program with a run; it goes nowhere else.
 */

export type Wanted =
  | { type: "Card"; name: string }
  /** One more card of this subtype, with a name that the bot doesn't have yet. */
  | { type: "NewOfType"; subtype: string };

export type Until =
  | { type: "ItWins" }
  | { type: "XIsAtLeast"; x: number }
  /** The bot has that many creatures. */
  | { type: "Creatures"; count: number }
  /** The bot's own turn of that number. */
  | { type: "Turn"; turn: number };

/** A card goes by the name of its front face. */
export type PlanRule =
  | { type: "FindFirst"; wanted: Wanted[] }
  | { type: "PlayEarly"; card: string }
  | { type: "SaveUntil"; card: string; until: Until }
  | { type: "UseEveryTurn"; card: string }
  | { type: "SpareMana"; card: string }
  | { type: "StopAtLife"; card: string; life: number };

/** Where two rules contradict each other, the earlier one wins. */
export interface GamePlan {
  rules: PlanRule[];
}

type Fields = Record<string, unknown>;

const isFields = (value: unknown): value is Fields =>
  typeof value === "object" && value !== null && !Array.isArray(value);
const isCount = (value: unknown) => Number.isInteger(value) && (value as number) >= 0;

function isWanted(value: unknown): boolean {
  if (!isFields(value)) return false;
  switch (value.type as Wanted["type"]) {
    case "Card": return typeof value.name === "string";
    case "NewOfType": return typeof value.subtype === "string";
    default: return false;
  }
}

function isUntil(value: unknown): boolean {
  if (!isFields(value)) return false;
  switch (value.type as Until["type"]) {
    case "ItWins": return true;
    case "XIsAtLeast": return isCount(value.x);
    case "Creatures": return isCount(value.count);
    case "Turn": return isCount(value.turn);
    default: return false;
  }
}

/** Whether this version can say what the rule means. A plan from a newer one may have others. */
export function isKnownRule(rule: PlanRule): boolean {
  const fields: Fields = { ...rule };
  switch (rule.type) {
    case "FindFirst":
      return Array.isArray(fields.wanted) && fields.wanted.length > 0 && fields.wanted.every(isWanted);
    case "PlayEarly":
    case "UseEveryTurn":
    case "SpareMana": return typeof fields.card === "string";
    case "SaveUntil": return typeof fields.card === "string" && isUntil(fields.until);
    case "StopAtLife": return typeof fields.card === "string" && isCount(fields.life);
    default: return false;
  }
}

/** The plan in what was kept with a deck, or null when there is none. A rule that this version doesn't know stays in it. */
export function readGamePlan(value: unknown): GamePlan | null {
  if (!isFields(value) || !Array.isArray(value.rules) || value.rules.length === 0) return null;
  const isRule = (rule: unknown) => isFields(rule) && typeof rule.type === "string";
  return value.rules.every(isRule) ? (value as unknown as GamePlan) : null;
}
