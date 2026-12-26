import { resolve } from "node:path";
import { defineConfig } from "@playwright/test";

import base from "./playwright.config";

/**
 * The bot games of the finished Windows download: `pnpm test:e2e --config playwright.package.config.ts` with the
 * package's folder in SOLO_PACKAGE. Its program is started without start.bat, which would open a second browser beside
 * the one that is measured; `scripts/try_solo_package.py` tries start.bat. Without SOLO_PACKAGE the address must be
 * served already, by whatever is to be tried there.
 */
const folder = process.env.SOLO_PACKAGE;
const address = process.env.SOLO_ADDRESS ?? "http://localhost:5180";

export default defineConfig({
  ...base,
  testMatch: /soloBots\.spec\.ts$/,
  webServer: folder
    ? {
      command: "solo-lab.exe serve --dir app --port 5180",
      cwd: resolve(folder),
      url: `${address}/solo/health`,
      reuseExistingServer: false,
      // A program that Windows has never seen is scanned before it runs.
      timeout: 120_000,
      stdout: "pipe",
    }
    : undefined,
  // The same games come out the same, so a second try says nothing that the first one didn't.
  retries: 0,
  timeout: 600_000,
  use: { ...base.use, baseURL: address, actionTimeout: 15_000, screenshot: "only-on-failure" },
  reporter: process.env.CI ? [["list"], ["./e2e/pageAnnotations.ts"]] : "list",
});
