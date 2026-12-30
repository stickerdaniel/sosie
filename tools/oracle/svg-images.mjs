import { readdirSync, readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { join } from "node:path";
import { LAUNCH_ARGS, newPage } from "./lib.mjs";

const { chromium } = createRequire("/oracle/package.json")("playwright-core");
const [dir, out] = process.argv.slice(2);
const CANVAS = { light: "#ffffff", dark: "#0d1117" };
const ONE_TILE = ["default-tile", "max-untiled-layer"].flatMap((v) => [`--${v}-width=4096`, `--${v}-height=4096`]);
const browser = await chromium.launch({ args: [...LAUNCH_ARGS, ...ONE_TILE] });
for (const dpr of [1, 2]) {
  for (const theme of ["light", "dark"]) {
    const { context, page } = await newPage(browser, { width: 800, height: 600, dpr, theme });
    for (const file of readdirSync(dir).filter((f) => f.endsWith(".svg")).sort()) {
      const uri = `data:image/svg+xml;base64,${readFileSync(join(dir, file)).toString("base64")}`;
      await page.setContent(`<!doctype html><html style="color-scheme:${theme}"><body style="margin:0;background:${CANVAS[theme]}"><img id="i" style="display:block" src="${uri}">`);
      await page.waitForFunction(() => document.getElementById("i").complete);
      await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
      const [width, height] = await page.evaluate(() => {
        const r = document.getElementById("i").getBoundingClientRect();
        return [Math.round(r.width), Math.round(r.height)];
      });
      const name = file.replace(/\.svg$/, `-${dpr}x-${theme}.png`);
      await page.screenshot({ path: join(out, name), clip: { x: 0, y: 0, width, height } });
      console.log(`${name} ${width}x${height}`);
    }
    await context.close();
  }
}
await browser.close();
