import { mkdirSync } from "node:fs";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { sequence } from "../tests/mock.ts";
import { trace } from "../tests/traces.ts";
import { authorize, expect, landed, test } from "./fixtures.ts";

const OUT = process.env.SOSIE_MEDIA;
const CANARY = trace("review-6151527002");
const LINK = "link" in CANARY.input ? CANARY.input.link : "";

test.skip(!OUT, "set SOSIE_MEDIA to a directory to capture PR media");

async function still(page: Page): Promise<void> {
  await page.mouse.move(0, 0);
  await page.evaluate(() => (document.activeElement as HTMLElement | null)?.blur());
}

async function header(page: Page, name: string): Promise<void> {
  await page.evaluate(() => window.scrollTo(0, 0));
  await page.screenshot({ path: join(OUT!, `${name}.png`), clip: { x: 0, y: 0, width: page.viewportSize()!.width, height: 230 } });
}

for (const width of [1280, 390] as const) {
  test(`account pill at ${width} px, dark`, async ({ page, api, browserName }) => {
    test.skip(browserName !== "chromium");
    mkdirSync(OUT!, { recursive: true });
    await page.setViewportSize({ width, height: 900 });
    await page.emulateMedia({ colorScheme: "dark" });
    await page.goto("/", { waitUntil: "load" });
    await expect(page.locator("[data-demo-ready]")).toBeAttached();
    await landed(page);
    api.handle(sequence(CANARY.exchanges));
    await page.getByLabel("GitHub link").fill(LINK);
    await page.getByLabel("GitHub link").press("Enter");
    const notice = page.locator('[data-demo-banner="sign-in"]');
    await expect(notice).toBeVisible({ timeout: 30_000 });
    await page.waitForTimeout(1500);
    await still(page);
    await header(page, `${width}-dark-signed-out`);
    await authorize(page, () => notice.getByRole("button", { name: "Sign in", exact: true }).click());
    await landed(page);
    await expect(page.locator('[data-auth="account"]')).toHaveText("octocat");
    await page.waitForTimeout(1500);
    await still(page);
    await header(page, `${width}-dark-signed-in`);
    await page.locator('[data-auth="account"]').click();
    await page.mouse.move(0, 0);
    await expect(page.locator("#account-menu")).toBeVisible();
    await header(page, `${width}-dark-menu`);
  });
}
