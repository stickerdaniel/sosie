import { defineConfig, devices } from "@playwright/test";

const base = "https://127.0.0.1:8790";

export default defineConfig({
  testDir: "tests",
  testMatch: /demo\.bench\.spec\.ts$/,
  workers: 1,
  reporter: "list",
  use: { baseURL: base, ignoreHTTPSErrors: true },
  projects: [
    { name: "chromium", use: devices["Desktop Chrome"] },
    { name: "firefox", use: devices["Desktop Firefox"] },
    { name: "webkit", use: devices["Desktop Safari"] },
  ],
  webServer: {
    command: "bun tests/stage.ts && bun tests/pace.ts",
    url: `${base}/demo-test/`,
    ignoreHTTPSErrors: true,
    reuseExistingServer: false,
    timeout: 60_000,
  },
});
