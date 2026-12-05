import { createRequire } from "node:module";

const { chromium } = createRequire("/oracle/package.json")("playwright-core");

export const FIXED_CLOCK = new Date("2026-11-26T00:00:00Z");
export const LAUNCH_ARGS = ["--font-render-hinting=none", "--disable-lcd-text"];
export const BLOCKED_URLS = ["https://collector.github.com/*", "https://api.github.com/_private/browser/stats"];

export async function launch() {
  return chromium.launch({ args: LAUNCH_ARGS });
}

export async function newPage(browser, { width = 800, height = 1200, dpr = 2, theme = "light" } = {}) {
  const context = await browser.newContext({
    viewport: { width, height },
    deviceScaleFactor: dpr,
    colorScheme: theme,
    locale: "en-US",
    timezoneId: "UTC",
  });
  await context.clock.setFixedTime(FIXED_CLOCK);
  const page = await context.newPage();
  return { context, page };
}

export async function visit(tab, url) {
  const cdp = await tab.context().newCDPSession(tab);
  await cdp.send("Network.enable");
  await cdp.send("Network.setBlockedURLs", { urls: BLOCKED_URLS });
  return tab.goto(url, { waitUntil: "networkidle" });
}

export async function clipScrollers(page) {
  await page.addStyleTag({ content: ".markdown-body :is(pre, table) { overflow: clip !important; }" });
  await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
}
