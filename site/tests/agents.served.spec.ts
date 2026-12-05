import { readdirSync } from "node:fs";
import { expect, test } from "@playwright/test";

test.beforeEach(({ browserName }) => test.skip(browserName !== "chromium", "the served bytes and headers do not depend on the engine"));

const SURFACES = [
  { path: "/", type: "text/html; charset=utf-8" },
  { path: "/index.md", type: "text/markdown; charset=utf-8" },
  { path: "/llms.txt", type: "text/plain; charset=utf-8" },
  { path: "/robots.txt", type: "text/plain; charset=utf-8" },
  { path: "/sitemap.xml", type: "application/xml" },
  ...["/about", "/contact", "/privacy"].flatMap((path) => [
    { path, type: "text/html; charset=utf-8" },
    { path: `${path}.md`, type: "text/markdown; charset=utf-8" },
  ]),
];

for (const { path, type } of SURFACES) {
  test(`${path} answers 200 as ${type} without a redirect`, async ({ request }) => {
    const response = await request.get(path, { maxRedirects: 0 });
    expect(response.status()).toBe(200);
    expect(response.headers()["content-type"]).toBe(type);
  });
}

for (const path of ["/nowhere", "/missing.md", "/.well-known/ard.json"]) {
  test(`${path} answers 404 with the not-found page`, async ({ request }) => {
    const response = await request.get(path, { maxRedirects: 0 });
    expect(response.status()).toBe(404);
    expect(response.headers()["content-type"]).toBe("text/html; charset=utf-8");
    expect(await response.text()).toContain("Page not found");
  });
}

test("the home page links resolve: canonical, Markdown twin, llms.txt and social image", async ({ page, request }) => {
  await page.goto("/");
  const local = (href: string | null) => new URL(href!).pathname;
  const hrefs = await page.locator('head link[rel="canonical"], head link[rel="alternate"]').evaluateAll((links) => links.map((link) => link.getAttribute("href")));
  const image = await page.locator('head meta[property="og:image"]').getAttribute("content");
  expect(hrefs.map(local)).toEqual(["/", "/index.md", "/llms.txt"]);
  for (const href of [...hrefs, image]) expect((await request.get(local(href), { maxRedirects: 0 })).status(), href!).toBe(200);
  expect((await request.get(local(image))).headers()["content-type"]).toBe("image/png");
});

for (const path of ["/llms.txt", "/index.md", "/about.md", "/contact.md", "/privacy.md"]) {
  test(`${path} links and embeds only absolute URLs`, async ({ request }) => {
    const text = await (await request.get(path)).text();
    const targets = [...text.matchAll(/\]\(([^)\s]+)\)|\b(?:src|srcset)="([^"]+)"/g)].map((match) => match[1] ?? match[2]!);
    expect(targets.length).toBeGreaterThan(0);
    expect(targets.filter((target) => !/^(https:\/\/|#)/.test(target))).toEqual([]);
  });
}

test("robots.txt names the sitemap, and the sitemap lists the canonical pages", async ({ request }) => {
  const robots = await (await request.get("/robots.txt")).text();
  const sitemap = robots.match(/^Sitemap: (\S+)$/m)?.[1];
  expect(sitemap).toBe("https://sosie.page/sitemap.xml");
  const xml = await (await request.get(new URL(sitemap!).pathname)).text();
  expect([...xml.matchAll(/<loc>([^<]+)<\/loc>/g)].map((match) => match[1])).toEqual(["/", "/about", "/contact", "/privacy"].map((path) => `https://sosie.page${path}`));
});

test("hashed assets cache for a year and the pages revalidate", async ({ request }) => {
  const asset = readdirSync("build/_app/immutable/entry").find((name) => name.endsWith(".js"));
  const cached = await request.get(`/_app/immutable/entry/${asset}`);
  expect(cached.headers()["cache-control"]).toBe("public, max-age=31536000, immutable");
  for (const path of ["/", "/index.md", "/llms.txt"]) expect((await request.get(path)).headers()["cache-control"], path).not.toContain("immutable");
});

test("the 404 page hydrates and its theme switch works", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (error) => errors.push(error.message));
  const response = await page.goto("/nowhere/deeper", { waitUntil: "networkidle" });
  expect(response!.status()).toBe(404);
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Page not found");
  const toggle = page.getByRole("switch", { name: "Dark theme" });
  await toggle.click();
  await expect(page.locator("html")).toHaveClass(/\bdark\b/);
  await page.getByRole("link", { name: "Go to the home page" }).click();
  await expect(page).toHaveURL("/");
  expect(errors).toEqual([]);
});
