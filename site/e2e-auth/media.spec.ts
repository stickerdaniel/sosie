import { mkdirSync } from "node:fs";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { LIMIT_NOTICE } from "../src/lib/demo/on/copy.ts";
import { sequence } from "../tests/mock.ts";
import { trace } from "../tests/traces.ts";
import { authorize, expect, test } from "./fixtures.ts";

const OUT = process.env.SOSIE_MEDIA;
const COMMENT = trace("issue-comment");
const LINK = "link" in COMMENT.input ? COMMENT.input.link : "";

test.skip(!OUT, "set SOSIE_MEDIA to a directory to capture PR media");

async function shot(page: Page, name: string): Promise<void> {
  await page.locator("[data-demo-ready]").evaluate((node) => window.scrollTo(0, node.getBoundingClientRect().top + window.scrollY - 24));
  await page.mouse.move(0, 0);
  await page.evaluate(() => (document.activeElement as HTMLElement | null)?.blur());
  await page.screenshot({ path: join(OUT!, `${name}.png`) });
}

for (const width of [1440, 390] as const) {
  for (const theme of ["light", "dark"] as const) {
    test(`sign-in states at ${width} px, ${theme}`, async ({ page, api, browserName }) => {
      test.skip(browserName !== "chromium");
      mkdirSync(OUT!, { recursive: true });
      await page.setViewportSize({ width, height: width === 390 ? 844 : 960 });
      await page.emulateMedia({ colorScheme: theme });
      await page.goto("/", { waitUntil: "load" });
      await expect(page.locator("[data-demo-ready]")).toBeAttached();
      api.handle(sequence([{ ...COMMENT.exchanges[0]!, status: 403, headers: { "X-RateLimit-Remaining": "0", "X-RateLimit-Reset": String(Math.floor(Date.now() / 1000) + 1390) }, body: { text: "{}" } }]));
      await page.getByLabel("GitHub link").fill(LINK);
      await page.getByLabel("GitHub link").press("Enter");
      const offer = page.getByRole("button", { name: LIMIT_NOTICE.action });
      await expect(offer).toBeVisible();
      await shot(page, `quota-${width}-${theme}`);
      api.handle(sequence(COMMENT.exchanges));
      await authorize(page, () => offer.click());
      await expect(page.getByText("Signed in as")).toBeVisible({ timeout: 15_000 });
      await expect(page.locator("[data-demo-image]")).toBeVisible({ timeout: 30_000 });
      await page.waitForTimeout(1500);
      await shot(page, `signed-in-${width}-${theme}`);
      await page.getByRole("button", { name: "Sign out" }).click();
      await expect(page.getByText("Signed out.")).toBeVisible();
      await shot(page, `signed-out-${width}-${theme}`);
    });
  }
}
