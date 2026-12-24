import { defineConfig } from "@playwright/test";

import solo from "./playwright.solo.config";

const [preview] = [solo.webServer].flat();

/**
 * Times the solo app: `pnpm test:e2e --config playwright.speed.config.ts`. SPEED_DIST is the folder of the built app,
 * `dist` when it is not set. Nothing is recorded while it runs: a trace takes a copy of the page around each step of
 * the test, on the page's own time.
 */
export default defineConfig({
  ...solo,
  testMatch: /soloSpeed\.spec\.ts$/,
  webServer: { ...preview!, command: `${preview!.command} --outDir ${process.env.SPEED_DIST ?? "dist"}` },
  timeout: 3_600_000,
  retries: 0,
  use: {
    ...solo.use, trace: "off", video: "off", screenshot: "off",
    // Settings of the browser's JavaScript and WASM compilers, to see what they do to the engine.
    launchOptions: { args: process.env.SPEED_JS_FLAGS ? [`--js-flags=${process.env.SPEED_JS_FLAGS}`] : [] },
  },
});
