import { readFileSync } from "node:fs";
import { basename } from "node:path";
import { stripVTControlCharacters } from "node:util";
import type { Reporter, TestCase, TestResult } from "@playwright/test/reporter";

/** GitHub cuts an annotation at 4096 characters, and shows ten of each level for a step. */
const LIMIT = 4000;

const escape = (text: string) => text.replaceAll("%", "%25").replaceAll("\r", "%0D").replaceAll("\n", "%0A");

function annotate(level: "error" | "warning" | "notice", title: string, text: string): void {
  const name = escape(title).replaceAll(":", "%3A").replaceAll(",", "%2C");
  process.stdout.write(`::${level} title=${name}::${escape(text.trim())}\n`);
}

/** Cuts a long text in its middle: a board's own controls are at the end of its page, and so is a start button. */
function fit(text: string, head = 900): string {
  return text.length <= LIMIT ? text : `${text.slice(0, head)}\n[cut]\n${text.slice(head + 7 - LIMIT)}`;
}

function attachment(result: TestResult, name: string): string {
  const found = result.attachments.find((each) => each.name === name);
  return found?.body?.toString("utf8") ?? (found?.path ? readFileSync(found.path, "utf8") : "");
}

/**
 * The named parts of a page snapshot, one a line: first what is open over the page or has just been said, then the
 * rest. The snapshot's nesting, its element numbers and its nameless boxes would fill an annotation by themselves.
 */
export function pageParts(snapshot: string): string {
  const first: string[] = [];
  const rest: string[] = [];
  let openAt = -1;
  for (const line of snapshot.split("\n")) {
    const indent = line.search(/\S/);
    if (indent < 0) continue;
    if (indent <= openAt) openAt = -1;
    const part = line.trim().replace(/^- /, "").replace(/ \[(ref|cursor)=[^\]]*\]/g, "").replace(/^(generic|text): |:$/g, "");
    if (openAt < 0 && /^'?(alertdialog|dialog|alert|status|menu)\b/.test(part)) openAt = indent;
    if (/^(generic|text|list|listitem|group|paragraph|button|img|img "Card back"|\/url: .*)$/.test(part)) continue;
    (openAt < 0 ? rest : first).push(part);
  }
  const opened = first.join("\n");
  return fit(`${opened}\n---\n${rest.join("\n")}`, Math.min(Math.max(opened.length, 900), LIMIT - 1200));
}

/**
 * Says in GitHub annotations how the run went: for each test that failed the errors of all its attempts and what the
 * page showed, and one summary. A run's log and traces can only be read by someone signed in to GitHub, its
 * annotations by anyone.
 */
export default class PageAnnotations implements Reporter {
  private readonly tests: string[] = [];
  private failed = false;

  onTestEnd(test: TestCase, result: TestResult): void {
    const outcome = test.outcome();
    if (result.status === "skipped" || (outcome === "unexpected" && result.retry < test.retries)) return;
    const notes = test.results.flatMap((attempt) => attempt.annotations).filter(({ type }) => type === "saw");
    this.tests.push([
      `${outcome === "expected" ? "passed" : outcome === "flaky" ? "passed on another try" : "FAILED"} (${Math.round(result.duration / 1000)} s): ${test.parent.title} ${test.title}`,
      ...new Set(notes.map(({ description }) => `  saw: ${description}`)),
    ].join("\n"));
    if (outcome === "expected") return;

    const attempts = test.results.filter((attempt) => attempt.status !== test.expectedStatus);
    const errors = attempts.map((attempt) => [
      `Attempt ${attempt.retry + 1}`,
      ...attempt.errors.map(({ message = "", location }) =>
        `${stripVTControlCharacters(message).slice(0, 900)}\n  at ${location ? `${basename(location.file)}:${location.line}` : "?"}`),
      attachment(attempt, "game").slice(0, 900),
    ].join("\n"));
    annotate(outcome === "flaky" ? "warning" : "error", test.title, fit(errors.join("\n\n"), LIMIT / 2));
    if (outcome === "flaky") return;
    this.failed = true;
    // Playwright's own file repeats the error and the test's source around the page.
    const snapshot = /```yaml\n([\s\S]*?)```/.exec(attachment(result, "error-context"))?.[1];
    if (snapshot) annotate("notice", `Page at failure - ${test.title}`, pageParts(snapshot));
  }

  onEnd(): void {
    const app = process.env.SOLO_APP_BUILD;
    annotate(this.failed ? "warning" : "notice", "Solo browser test", fit([...(app ? [`The app was built from ${app}`] : []), ...this.tests].join("\n")));
  }
}
