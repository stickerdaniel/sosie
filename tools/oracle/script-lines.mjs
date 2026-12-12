import { readFileSync, writeFileSync } from "node:fs";
import { launch, newPage } from "./lib.mjs";

const SANS = `"Mona Sans VF", -apple-system, BlinkMacSystemFont, "Segoe UI", "Noto Sans", Helvetica, Arial, sans-serif, "Apple Color Emoji", "Segoe UI Emoji"`;
const MONO = `ui-monospace, SFMono-Regular, "SF Mono", Menlo, Consolas, "Liberation Mono", monospace`;
const WIDTHS = [0, 120, 240, 454];

const [input, output] = process.argv.slice(2);
const texts = JSON.parse(readFileSync(input, "utf8"));
const browser = await launch();
const { page } = await newPage(browser, { width: 800, height: 600, dpr: 1 });
await page.setContent(`<!doctype html><meta charset="utf-8"><body style="margin:0"></body>`);
const cases = [];
for (const [stack, family] of [["sans", SANS], ["mono", MONO]]) {
  for (const width of WIDTHS) {
    for (const text of texts) {
      const lines = await page.evaluate(
        ({ text, width, family }) => {
          const p = document.createElement("p");
          p.style.cssText = `margin:0;width:${width}px;font:16px/24px ${family};white-space:normal;word-break:normal;overflow-wrap:normal`;
          p.textContent = text;
          document.body.replaceChildren(p);
          const node = p.firstChild;
          const left = p.getBoundingClientRect().left;
          const out = [];
          let top = null;
          for (const { index, segment } of new Intl.Segmenter("en", { granularity: "grapheme" }).segment(text)) {
            const range = document.createRange();
            range.setStart(node, index);
            range.setEnd(node, index + segment.length);
            const rect = range.getClientRects()[0];
            if (!rect || /^\s+$/.test(segment)) continue;
            if (top === null || rect.top > top + 1) out.push({ start: index, right: rect.right - left });
            else out[out.length - 1].right = Math.max(out[out.length - 1].right, rect.right - left);
            top = rect.top;
          }
          return out;
        },
        { text, width, family },
      );
      cases.push({
        text,
        stack,
        width,
        starts: lines.slice(1).map((l) => Buffer.byteLength(text.slice(0, l.start))),
        rights: lines.map((l) => Math.round(l.right * 64) / 64),
      });
    }
  }
}
writeFileSync(output, `{\n "chromium": ${JSON.stringify(browser.version())},\n "cases": [\n${cases.map((c) => `  ${JSON.stringify(c)}`).join(",\n")}\n ]\n}\n`);
console.log(`${cases.length} cases`);
await browser.close();
