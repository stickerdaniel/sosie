import { existsSync, mkdirSync } from "node:fs";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "@playwright/test";
import sharp from "sharp";

const SITE = resolve(fileURLToPath(new URL("..", import.meta.url)));
const BUILD = join(SITE, "build");
const OUT = resolve(SITE, "../docs/banner");
const ORIGIN = "https://sosie.page";
const TILES = ["issue-comment", "pull-request-comment", "review-comment"];
const THEMES = ["light", "dark"] as const;
const BANNER = { width: 830, padding: 2, gap: 12, art: 190 };

if (!existsSync(join(BUILD, "index.html"))) throw new Error(`${BUILD}: no site build, run bun run build first`);
mkdirSync(OUT, { recursive: true });

const browser = await chromium.launch({ args: ["--font-render-hinting=none", "--disable-lcd-text"] });
for (const theme of THEMES) {
  const page = await browser.newPage({ viewport: { width: 1012, height: 900 }, deviceScaleFactor: 3, colorScheme: theme });
  await page.route("**/*", (route) => {
    const url = new URL(route.request().url());
    if (url.origin !== ORIGIN) return route.abort();
    const file = join(BUILD, url.pathname === "/" ? "index.html" : decodeURIComponent(url.pathname));
    return existsSync(file) ? route.fulfill({ path: file }) : route.fulfill({ status: 404 });
  });
  await page.goto(`${ORIGIN}/`, { waitUntil: "load" });
  await page.locator(`li[data-tile] img`).first().waitFor({ state: "attached" });
  await page.evaluate(
    async ({ tiles, banner }) => {
      const box = document.createElement("div");
      box.id = "banner";
      Object.assign(box.style, {
        width: `${banner.width}px`,
        padding: `${banner.padding}px`,
        display: "grid",
        gridTemplateColumns: `repeat(${tiles.length}, 1fr)`,
        gap: `${banner.gap}px`,
      });
      for (const id of tiles) {
        const figure = document.querySelector(`li[data-tile="${id}"] figure`);
        if (!figure) throw new Error(`the home page has no tile ${id}`);
        const tile = figure.cloneNode(true) as HTMLElement;
        Object.assign(tile.querySelector<HTMLElement>(".tile-art")!.style, { height: `${banner.art}px`, minHeight: "0" });
        tile.querySelector("figcaption p")?.remove();
        for (const img of tile.querySelectorAll("img")) img.loading = "eager";
        box.append(tile);
      }
      document.body.prepend(box);
      await Promise.all([...box.querySelectorAll("img")].map((img) => img.decode()));
      await document.fonts.ready;
    },
    { tiles: TILES, banner: BANNER },
  );
  const png = await page.locator("#banner").screenshot({ omitBackground: true, animations: "disabled" });
  const file = join(OUT, `banner-${theme}.webp`);
  const { width, height, size } = await sharp(png).webp({ lossless: true, effort: 6 }).toFile(file);
  console.log(`${file}: ${width}x${height} px, ${size} bytes`);
  await page.close();
}
await browser.close();
