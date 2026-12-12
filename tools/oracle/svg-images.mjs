import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { launch, newPage } from "./lib.mjs";

const [dir, out] = process.argv.slice(2);
const browser = await launch();
const { page } = await newPage(browser, { width: 800, height: 600, dpr: 2 });
for (const file of readdirSync(dir).filter((f) => f.endsWith(".svg")).sort()) {
  const uri = `data:image/svg+xml;base64,${readFileSync(join(dir, file)).toString("base64")}`;
  await page.setContent(`<!doctype html><body style="margin:0;background:#fff"><img id="i" style="display:block" src="${uri}">`);
  await page.waitForFunction(() => document.getElementById("i").complete);
  await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
  const [width, height] = await page.evaluate(() => {
    const r = document.getElementById("i").getBoundingClientRect();
    return [Math.round(r.width), Math.round(r.height)];
  });
  await page.screenshot({ path: join(out, file.replace(/\.svg$/, ".png")), clip: { x: 0, y: 0, width, height } });
  console.log(`${file} ${width}x${height}`);
}
await browser.close();
