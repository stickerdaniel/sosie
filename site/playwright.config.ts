import { defineConfig, devices } from "@playwright/test";

const port = 8788;
const SERVED = /(served|pages)\.spec\.ts$/;

export default defineConfig({
  testDir: "tests",
  forbidOnly: Boolean(process.env.CI),
  reporter: process.env.CI ? [["list"], ["github"]] : "list",
  use: { baseURL: `http://127.0.0.1:${port}` },
  projects: [
    { name: "build", testMatch: ["build.spec.ts", "install.spec.ts"] },
    { name: "chromium", testMatch: SERVED, use: devices["Desktop Chrome"] },
    { name: "firefox", testMatch: SERVED, use: devices["Desktop Firefox"] },
    { name: "webkit", testMatch: SERVED, use: devices["Desktop Safari"] },
    { name: "lighthouse", testMatch: "lighthouse.spec.ts", dependencies: ["build", "chromium", "firefox", "webkit"] },
  ],
  webServer: {
    command: `bun tests/stage.ts && wrangler pages dev .pages --ip 127.0.0.1 --port ${port} --show-interactive-dev-session=false`,
    url: `http://127.0.0.1:${port}/`,
    env: { WRANGLER_SEND_METRICS: "false" },
    reuseExistingServer: false,
    timeout: 60_000,
  },
});
