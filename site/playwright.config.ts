import { defineConfig, devices } from "@playwright/test";
import { BUILDS } from "./plugins/demo.ts";

const port = BUILDS.flag.port;
const SERVED = /(served|pages)\.spec\.ts$/;

export default defineConfig({
  testDir: "tests",
  forbidOnly: Boolean(process.env.CI),
  reporter: process.env.CI ? [["list"], ["github"]] : "list",
  use: { baseURL: `http://127.0.0.1:${port}` },
  projects: [
    { name: "build", testMatch: ["build.spec.ts", "install.spec.ts", "variants.spec.ts"] },
    { name: "chromium", testMatch: SERVED, use: devices["Desktop Chrome"] },
    { name: "firefox", testMatch: SERVED, use: devices["Desktop Firefox"] },
    { name: "webkit", testMatch: SERVED, use: devices["Desktop Safari"] },
  ],
  webServer: [
    {
      command: `bun tests/stage.ts && wrangler pages dev ${BUILDS.flag.staged} --ip 127.0.0.1 --port ${port} --show-interactive-dev-session=false`,
      url: `http://127.0.0.1:${port}/`,
      env: { WRANGLER_SEND_METRICS: "false" },
      reuseExistingServer: false,
      timeout: 60_000,
    },
    {
      command: `until curl -sf http://127.0.0.1:${port}/ > /dev/null; do sleep 0.3; done; wrangler pages dev ${BUILDS.other.staged} --ip 127.0.0.1 --port ${BUILDS.other.port} --show-interactive-dev-session=false`,
      url: `http://127.0.0.1:${BUILDS.other.port}/`,
      env: { WRANGLER_SEND_METRICS: "false" },
      reuseExistingServer: false,
      timeout: 90_000,
    },
  ],
});
