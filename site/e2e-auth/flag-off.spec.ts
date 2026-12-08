import { counted, expect, storageReads, test } from "./fixtures.ts";

test.use({ variant: "off" });

test("a landing-shaped URL with auth cookies present runs no auth code", async ({ page, context, auth }) => {
  await counted(context);
  await context.addCookies(
    ["sosie_signed_in", "sosie_out", "sosie_try"].map((name) => ({ name, value: "a".repeat(32), url: `${auth.origin}/`, secure: true, sameSite: "Lax" as const })),
  );
  const target = `/?code=c&state=${"a".repeat(32)}`;
  await page.goto(target, { waitUntil: "load" });
  await page.waitForTimeout(500);
  expect(auth.proxy.auth()).toEqual([]);
  expect(await storageReads(page)).toBe(0);
  expect(new URL(page.url()).search).toBe(`?code=c&state=${"a".repeat(32)}`);
});
