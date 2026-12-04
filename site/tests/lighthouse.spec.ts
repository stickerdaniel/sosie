import { chromium, expect, test } from "@playwright/test";
import lighthouse from "lighthouse";

const PORT = 9333;
const RUNS = 3;
const METRICS = ["first-contentful-paint", "largest-contentful-paint", "total-blocking-time", "cumulative-layout-shift", "speed-index"];

test("Lighthouse rates the home page 95 or more for mobile performance, as the median of three audits", async ({ baseURL }) => {
  test.setTimeout(180_000);
  const browser = await chromium.launch({ args: [`--remote-debugging-port=${PORT}`] });
  const runs: { score: number; detail: string }[] = [];
  try {
    for (let run = 0; run < RUNS; run++) {
      const result = await lighthouse(`${baseURL}/`, { port: PORT, onlyCategories: ["performance"], logLevel: "error", output: "json" });
      const lhr = result!.lhr;
      expect(lhr.configSettings.formFactor).toBe("mobile");
      const score = Math.round(lhr.categories.performance!.score! * 100);
      const metrics = METRICS.map((id) => `${id} ${lhr.audits[id]!.displayValue}`).join(", ");
      runs.push({ score, detail: `${score} (${metrics}; LCP element ${JSON.stringify(lhr.audits["lcp-breakdown-insight"]?.details ?? {}).match(/"selector":"([^"]+)"/)?.[1] ?? "unavailable"})` });
    }
  } finally {
    await browser.close();
  }
  const detail = runs.map((run) => run.detail).join("\n");
  test.info().annotations.push({ type: "performance", description: detail });
  expect(runs.map((run) => run.score).toSorted((a, b) => a - b)[Math.floor(RUNS / 2)], detail).toBeGreaterThanOrEqual(95);
});
