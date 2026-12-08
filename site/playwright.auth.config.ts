import { defineConfig, devices } from "@playwright/test";

export default defineConfig({
  testDir: "e2e-auth",
  testMatch: /\.spec\.ts$/,
  forbidOnly: Boolean(process.env.CI),
  reporter: process.env.CI ? [["list"], ["github"]] : "list",
  timeout: 120_000,
  use: { trace: "off", screenshot: "off", video: "off" },
  projects: [
    { name: "chromium", use: { ...devices["Desktop Chrome"], launchOptions: { ignoreDefaultArgs: ["--disable-back-forward-cache"] } } },
    { name: "firefox", use: devices["Desktop Firefox"] },
    { name: "webkit", use: devices["Desktop Safari"] },
  ],
});
