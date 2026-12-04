import { readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "@playwright/test";
import { FIXTURE, headersFor } from "./headers.ts";
import { ROOT } from "./paths.ts";

const SITE = join(ROOT, "site/static/_headers");

test("the CSP fixture equals site/static/_headers", () => {
  expect(readFileSync(FIXTURE, "utf8")).toBe(readFileSync(SITE, "utf8"));
});

test("the fixture sets a Content-Security-Policy", () => {
  expect(headersFor("/worker.js")["content-security-policy"]).toContain("'wasm-unsafe-eval'");
});

for (const path of ["/", "/page.js", "/worker.js", "/pkg/sosie_web.js", "/pkg/sosie_web_bg.wasm", "/fonts/NotoSansHebrew-Regular.ttf"]) {
  test(`${path} carries every header of the fixture`, async ({ request }) => {
    const response = await request.get(path);
    expect(response.status()).toBe(200);
    expect(response.headers()).toMatchObject(headersFor(path));
  });
}
