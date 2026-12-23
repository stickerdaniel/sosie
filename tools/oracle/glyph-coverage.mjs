import { writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { launch, newPage } from "./lib.mjs";

const { PNG } = createRequire("/oracle/package.json")("pngjs");

const STACKS = {
  sans: `"Mona Sans VF", -apple-system, BlinkMacSystemFont, "Segoe UI", "Noto Sans", Helvetica, Arial, sans-serif, "Apple Color Emoji", "Segoe UI Emoji"`,
  mono: `ui-monospace, SFMono-Regular, "SF Mono", Menlo, Consolas, "Liberation Mono", monospace`,
};
const SIZES = [9, 12, 14, 17.5, 24, 40];
const DPRS = [1, 2, 3];
const LINE = 60;
const LEFT = 10;
const GLYPHS = [
  ["sans", "400", "−-_|l"],
  ["mono", "400", "−-_|."],
  ["sans", "600", "−"],
  ["sans", "700", "−"],
];
const TEXT = ["o", "S", "8", "g", "○", "あ", "−", "→", "●", "├", "►", "漢", "لا", "ש", "Հ", "ক্ষ", "हिं", "ქ", "ខ្មែ", "ທີ່", "கொ", "ที่", "⬡"];
const STYLES = ["400", "600", "italic 400", "italic 700"];

const [output] = process.argv.slice(2);
if (!output) {
  console.error("usage: glyph-coverage.mjs <out.json>");
  process.exit(2);
}
const rects = GLYPHS.flatMap(([stack, style, glyphs]) => [...glyphs].flatMap((glyph) => SIZES.map((size) => ({ stack, style, glyph, size }))));
const styled = STYLES.flatMap((style) => TEXT.map((glyph) => ({ stack: "sans", style, glyph, size: 14 })));
const browser = await launch();
const rows = [];
for (const dpr of DPRS) {
  const cases = dpr === 2 ? [...rects, ...styled] : rects;
  const { context, page } = await newPage(browser, { width: 200, height: cases.length * LINE, dpr });
  await page.setContent(
    `<!doctype html><html lang="en"><head><meta charset="utf-8"><style>body{margin:0;background:#fff;color:#1f2328}p{margin:0;position:absolute;left:${LEFT}px;line-height:${LINE}px;white-space:pre}</style></head><body></body></html>`,
  );
  const boxes = await page.evaluate(
    ([cases, stacks, line]) =>
      cases.map(({ stack, style, glyph, size }, i) => {
        const p = document.createElement("p");
        p.style.cssText = `top:${i * line}px;font:${style} ${size}px/${line}px ${stacks[stack]}`;
        p.textContent = `1 ${glyph} 2`;
        document.body.append(p);
        const range = document.createRange();
        range.setStart(p.firstChild, 2);
        range.setEnd(p.firstChild, 2 + glyph.length);
        const { x, width } = range.getBoundingClientRect();
        return { x, width };
      }),
    [cases, STACKS, LINE],
  );
  const png = PNG.sync.read(await page.screenshot({ fullPage: true }));
  await context.close();
  for (const [i, c] of cases.entries()) {
    const side = c.style.startsWith("italic") ? Math.ceil((c.size * dpr) / 4) : 1;
    const x = Math.floor(boxes[i].x * dpr) - side;
    const w = Math.ceil((boxes[i].x + boxes[i].width) * dpr) + side - x;
    const lines = [];
    for (let y = 0; y < LINE * dpr; y++) {
      const at = (i * LINE * dpr + y) * png.width + x;
      const row = Array.from({ length: w }, (_, k) => png.data[(at + k) * 4 + 1]);
      if (row.some((v) => v < 255)) lines.push([y, row]);
    }
    rows.push({ ...c, dpr, x: x - LEFT * dpr, lines });
  }
}
const chromium = browser.version();
await browser.close();
writeFileSync(output, `{\n  "chromium": ${JSON.stringify(chromium)},\n  "line": ${LINE},\n  "cases": [\n${rows.map((r) => `    ${JSON.stringify(r)}`).join(",\n")}\n  ]\n}\n`);
console.log(`${rows.length} cases`);
