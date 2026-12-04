import { chromium, expect, test } from "@playwright/test";
import lighthouse from "lighthouse";

const PORT = 9333;
const RUNS = 3;

test("Lighthouse rates the home page 95 or more for mobile performance, as the median of three audits", async ({ baseURL }) => {
  test.setTimeout(180_000);
  const browser = await chromium.launch({ args: [`--remote-debugging-port=${PORT}`] });
  const scores: number[] = [];
  try {
    for (let run = 0; run < RUNS; run++) {
      const result = await lighthouse(`${baseURL}/`, { port: PORT, onlyCategories: ["performance"], logLevel: "error", output: "json" });
      const lhr = result!.lhr;
      expect(lhr.configSettings.formFactor).toBe("mobile");
      scores.push(Math.round(lhr.categories.performance!.score! * 100));
    }
  } finally {
    await browser.close();
  }
  test.info().annotations.push({ type: "performance", description: scores.join(", ") });
  expect(scores.toSorted((a, b) => a - b)[Math.floor(RUNS / 2)], scores.join(", ")).toBeGreaterThanOrEqual(95);
});
