import { defineConfig } from "@playwright/test";

import base from "./playwright.config";

/**
 * The solo practice spec alone, against the app in `dist`: `pnpm test:e2e --config playwright.solo.config.ts`.
 * The default configuration runs the same spec, but it also builds and serves the settlement proof, which needs
 * the engine files in `src/wasm`. The solo download is tested from its finished `dist`, where they are not.
 */
const [preview] = [base.webServer].flat();

export default defineConfig({
  ...base,
  testMatch: /soloPractice\.spec\.ts$/,
  webServer: preview,
  // The tests of the one file can then be shared out among machines. On each of them they still run one by one.
  fullyParallel: true,
  // Whole games, with up to three opponents' turns between the player's own.
  timeout: 600_000,
  // A control that never appears is named after 15 seconds, not when the whole test runs out of time.
  use: { ...base.use, actionTimeout: 15_000 },
  reporter: process.env.CI ? [["list"], ["./e2e/pageAnnotations.ts"]] : "list",
});
