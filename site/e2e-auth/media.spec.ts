import { mkdirSync } from "node:fs";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { sequence } from "../tests/mock.ts";
import { trace } from "../tests/traces.ts";
import { authorize, expect, landed, test } from "./fixtures.ts";

const OUT = process.env.SOSIE_MEDIA;
const COMMENT = trace("issue-comment");
const LINK = "link" in COMMENT.input ? COMMENT.input.link : "";

test.skip(!OUT, "set SOSIE_MEDIA to a directory to capture PR media");

async function still(page: Page): Promise<void> {
  await page.mouse.move(0, 0);
  await page.evaluate(() => (document.activeElement as HTMLElement | null)?.blur());
}

async function header(page: Page, name: string): Promise<void> {
  await page.evaluate(() => window.scrollTo(0, 0));
  await page.screenshot({ path: join(OUT!, `${name}.png`), clip: { x: 0, y: 0, width: page.viewportSize()!.width, height: 230 } });
}

async function toolbar(page: Page, name: string): Promise<void> {
  const card = page.locator("[data-demo-ready]");
  await card.evaluate((node) => window.scrollTo(0, node.getBoundingClientRect().bottom + window.scrollY - 400));
  const box = (await card.boundingBox())!;
  await page.screenshot({ path: join(OUT!, `${name}.png`), clip: { x: 0, y: box.y + box.height - 170, width: page.viewportSize()!.width, height: 200 } });
}

for (const width of [1280, 390] as const) {
  for (const theme of ["dark", "light"] as const) {
    test(`account pill at ${width} px, ${theme}`, async ({ page, api, browserName }) => {
      test.skip(browserName !== "chromium");
      mkdirSync(OUT!, { recursive: true });
      await page.setViewportSize({ width, height: 900 });
      await page.emulateMedia({ colorScheme: theme });
      await page.goto("/", { waitUntil: "load" });
      await expect(page.locator("[data-demo-ready]")).toBeAttached();
      await landed(page);
      const pill = page.locator('[data-auth="account"]');
      await still(page);
      await header(page, `after-${width}-${theme}-signed-out`);
      api.handle(sequence(COMMENT.exchanges));
      await authorize(page, () => pill.click());
      await landed(page);
      await page.getByLabel("GitHub link").fill(LINK);
      await page.getByLabel("GitHub link").press("Enter");
      await expect(page.locator("[data-demo-image]")).toBeVisible({ timeout: 30_000 });
      await page.waitForTimeout(1500);
      await still(page);
      await header(page, `after-${width}-${theme}-signed-in`);
      await toolbar(page, `after-${width}-${theme}-toolbar`);
      await pill.click();
      await page.mouse.move(0, 0);
      await expect(page.locator("#account-menu")).toBeVisible();
      await header(page, `after-${width}-${theme}-menu`);
      await page.keyboard.press("Escape");
      await pill.focus();
      await page.evaluate(() => window.scrollTo(0, 0));
      await page.keyboard.press("Shift+Tab");
      await page.keyboard.press("Tab");
      await header(page, `after-${width}-${theme}-focus`);
    });
  }
}
