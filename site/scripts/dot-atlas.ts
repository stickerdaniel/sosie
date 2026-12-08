import { chromium } from "@playwright/test";
import sharp from "sharp";
import { ATLAS } from "../src/lib/demo/on/atlas.ts";

const width = ATLAS.cols * ATLAS.pitch;
const height = ATLAS.rows * ATLAS.pitch;
const at = (cell: number) => cell * ATLAS.pitch + ATLAS.dotAt;
const cells = Array.from({ length: ATLAS.steps }, (_, k) => `<i style="left:${at(k % ATLAS.cols)}px;top:${at(Math.floor(k / ATLAS.cols))}px;transform:scale(${k / (ATLAS.steps - 1)})"></i>`);
const html = `<style>html,body{margin:0;background:#000}i{position:absolute;width:${ATLAS.dot}px;height:${ATLAS.dot}px;border-radius:50%;background:#fff;will-change:transform}</style>${cells.join("")}`;

const browser = await chromium.launch();
for (const scale of ATLAS.scales) {
  const page = await browser.newPage({ viewport: { width, height }, deviceScaleFactor: scale });
  await page.setContent(html);
  const shot = await page.screenshot({ clip: { x: 0, y: 0, width, height } });
  await sharp(shot).extractChannel("red").png({ compressionLevel: 9 }).toFile(`src/lib/demo/on/dots-${scale}x.png`);
  await page.close();
}
await browser.close();
