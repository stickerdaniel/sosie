import { createRequire } from "node:module";

const { chromium } = createRequire("/oracle/package.json")("playwright-core");

export const FIXED_CLOCK = new Date("2026-11-26T00:00:00Z");
export const LAUNCH_ARGS = ["--font-render-hinting=none", "--disable-lcd-text"];
export const BLOCKED_URLS = ["https://collector.github.com/*", "https://api.github.com/_private/browser/stats"];

export async function launch(args = []) {
  return chromium.launch({ args: [...LAUNCH_ARGS, ...args] });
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
  await page.addStyleTag({ content: ".markdown-body :is(pre, table) { overflow: clip !important; min-width: 0; }" });
  await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
}

const STEADY_SHOTS = 10;

function layout(shot) {
  const baseline = (style, family) => {
    const line = document.createElement("div");
    line.style.cssText = `all: initial; position: absolute; font: ${style.fontStyle} ${style.fontWeight} ${style.fontSize} / ${style.lineHeight} ${family}`;
    line.append("x", Object.assign(document.createElement("span"), { style: "display: inline-block" }));
    document.body.append(line);
    const y = line.lastChild.getBoundingClientRect().bottom - line.getBoundingClientRect().top;
    line.remove();
    return y;
  };
  const bodies = [...document.querySelectorAll(".markdown-body")];
  const styles = new Map(bodies.flatMap((body) => [body, ...body.querySelectorAll("*")]).map((el) => getComputedStyle(el)).map((s) => [`${s.fontStyle} ${s.fontWeight} ${s.fontSize} ${s.lineHeight} ${s.fontFamily}`, s]));
  return {
    boxes: JSON.stringify(bodies.map((body) => body.getBoundingClientRect())),
    fallback: [...styles].filter(([, s]) => baseline(s, s.fontFamily) !== baseline(s, `${s.fontFamily}, "new list ${shot}"`)).map(([name]) => name),
  };
}

export async function steady(page) {
  let last = null;
  for (let shot = 0; shot < STEADY_SHOTS; shot++) {
    await page.screenshot({ fullPage: true, animations: "disabled", caret: "hide" });
    const now = await page.evaluate(layout, shot);
    if (now.fallback.length === 0 && now.boxes === last?.boxes) return;
    last = now;
  }
  throw new Error(`the page moves after ${STEADY_SHOTS} screenshots, fonts still loading: ${last.fallback.join("; ") || "none"}`);
}
