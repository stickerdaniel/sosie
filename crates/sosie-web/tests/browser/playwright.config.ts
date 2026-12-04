import { defineConfig } from "@playwright/test";
import { PORT } from "./paths.ts";

const BROWSERS = ["chromium", "firefox", "webkit"] as const;

export default defineConfig({
  testDir: ".",
  timeout: 300_000,
  fullyParallel: true,
  forbidOnly: !!process.env.CI,
  reporter: process.env.CI ? [["list"], ["json", { outputFile: "test-results/report.json" }]] : "list",
  use: { baseURL: `http://127.0.0.1:${PORT}` },
  webServer: {
    command: "node server.ts",
    url: `http://127.0.0.1:${PORT}/`,
    reuseExistingServer: !process.env.CI,
  },
  projects: [
    { name: "module", testMatch: /(headers|size)\.spec\.ts$/ },
    ...BROWSERS.map((browserName) => ({ name: browserName, testMatch: /gate\.spec\.ts$/, use: { browserName } })),
  ],
});
