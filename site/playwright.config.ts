import { defineConfig, devices } from "@playwright/test";
import { type Build, BUILDS } from "./plugins/demo.ts";

const port = BUILDS.flag.port;
const SERVED = /(served|pages)\.spec\.ts$/;
const serve = ({ staged, port }: Build) =>
  `wrangler pages dev ${staged} --ip 127.0.0.1 --port ${port} --inspector-port 0 --show-interactive-dev-session=false`;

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
      command: `bun tests/stage.ts && ${serve(BUILDS.flag)}`,
      url: `http://127.0.0.1:${port}/`,
      env: { WRANGLER_SEND_METRICS: "false" },
      reuseExistingServer: false,
      timeout: 60_000,
    },
    {
      command: `until curl -sf http://127.0.0.1:${port}/ > /dev/null; do sleep 0.3; done; ${serve(BUILDS.other)}`,
      url: `http://127.0.0.1:${BUILDS.other.port}/`,
      env: { WRANGLER_SEND_METRICS: "false" },
      reuseExistingServer: false,
      timeout: 90_000,
    },
  ],
});
