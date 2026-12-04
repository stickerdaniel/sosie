import { chromium, expect, test } from "@playwright/test";
import lighthouse from "lighthouse";

const PORT = 9333;

test("Lighthouse rates the home page 95 or more for mobile performance", async ({ baseURL }) => {
  const browser = await chromium.launch({ args: [`--remote-debugging-port=${PORT}`] });
  try {
    const result = await lighthouse(`${baseURL}/`, { port: PORT, onlyCategories: ["performance"], logLevel: "error", output: "json" });
    const lhr = result!.lhr;
    expect(lhr.configSettings.formFactor).toBe("mobile");
    const score = Math.round(lhr.categories.performance!.score! * 100);
    test.info().annotations.push({ type: "performance", description: String(score) });
    expect(score).toBeGreaterThanOrEqual(95);
  } finally {
    await browser.close();
  }
});
