import { defineConfig, devices } from "@playwright/test";

const port = 8788;

export default defineConfig({
  testDir: "tests",
  forbidOnly: Boolean(process.env.CI),
  reporter: process.env.CI ? [["list"], ["github"]] : "list",
  use: { baseURL: `http://127.0.0.1:${port}` },
  projects: [
    { name: "build", testMatch: "build.spec.ts" },
    { name: "chromium", testMatch: "served.spec.ts", use: devices["Desktop Chrome"] },
    { name: "firefox", testMatch: "served.spec.ts", use: devices["Desktop Firefox"] },
    { name: "webkit", testMatch: "served.spec.ts", use: devices["Desktop Safari"] },
  ],
  webServer: {
    command: `bun tests/stage.ts && wrangler pages dev .pages --ip 127.0.0.1 --port ${port} --show-interactive-dev-session=false`,
    url: `http://127.0.0.1:${port}/`,
    env: { WRANGLER_SEND_METRICS: "false" },
    reuseExistingServer: false,
    timeout: 60_000,
  },
});
