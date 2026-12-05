import { defineConfig, devices } from "@playwright/test";
import { variant } from "./plugins/demo.ts";

const base = "https://127.0.0.1:8790";
const on = variant(process.cwd(), "on").staged;
const firefoxMobile = { viewport: { width: 412, height: 839 }, deviceScaleFactor: 2.625, hasTouch: true, userAgent: devices["Desktop Firefox"].userAgent };

export default defineConfig({
  testDir: "tests",
  testMatch: /device\.bench\.spec\.ts$/,
  workers: 1,
  reporter: "list",
  timeout: 1_800_000,
  use: { baseURL: base, ignoreHTTPSErrors: true, colorScheme: "light" },
  projects: [
    { name: "chromium-mobile", use: { ...devices["Pixel 7"], browserName: "chromium" } },
    { name: "firefox-mobile", use: { ...firefoxMobile, browserName: "firefox" } },
    { name: "webkit-mobile", use: { ...devices["iPhone 15"], browserName: "webkit" } },
    { name: "chromium-desktop", use: devices["Desktop Chrome"] },
    { name: "firefox-desktop", use: devices["Desktop Firefox"] },
    { name: "webkit-desktop", use: devices["Desktop Safari"] },
  ],
  webServer: {
    command: `bun tests/stage.ts && bun tests/pace.ts ${on}`,
    url: `${base}/`,
    ignoreHTTPSErrors: true,
    reuseExistingServer: false,
    timeout: 120_000,
  },
});
