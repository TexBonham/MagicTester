import { readFileSync } from "node:fs";
import type { Reporter, TestCase, TestResult } from "@playwright/test/reporter";

const LIMIT = 6000;

function escape(text: string): string {
  return text.replaceAll("%", "%25").replaceAll("\r", "%0D").replaceAll("\n", "%0A");
}

/**
 * Says in a GitHub annotation what the page showed when a test failed, beside Playwright's own annotation of the
 * error. A run's log and traces can only be read by someone signed in to GitHub, its annotations by anyone.
 */
export default class PageAnnotations implements Reporter {
  onTestEnd(test: TestCase, result: TestResult): void {
    if (result.status === "skipped" || result.status === test.expectedStatus) return;
    const read = (name: string) => {
      const found = result.attachments.find((attachment) => attachment.name === name);
      return found?.body?.toString("utf8") ?? (found?.path ? readFileSync(found.path, "utf8") : "");
    };
    // Playwright's own file repeats the error and the test's source around the page.
    const page = /# Page snapshot\s+```yaml\n([\s\S]*?)```/.exec(read("error-context"))?.[1] ?? "";
    const text = `${read("game")}\n\n${page}`.trim().slice(0, LIMIT);
    const title = escape(test.title).replaceAll(":", "%3A").replaceAll(",", "%2C");
    if (text) process.stdout.write(`::notice title=Page at failure - ${title}::${escape(text)}\n`);
  }
}
