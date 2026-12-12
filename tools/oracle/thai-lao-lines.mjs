import { readFileSync, writeFileSync } from "node:fs";
import { launch, newPage } from "./lib.mjs";

const SANS = `"Mona Sans VF", -apple-system, BlinkMacSystemFont, "Segoe UI", "Noto Sans", Helvetica, Arial, sans-serif, "Apple Color Emoji", "Segoe UI Emoji"`;
const [input, output, widths = "0,60,120,240"] = process.argv.slice(2);
const WIDTHS = widths.split(",").map(Number);
const texts = JSON.parse(readFileSync(input, "utf8"));
const browser = await launch();
const { page } = await newPage(browser, { width: 800, height: 600, dpr: 1 });
await page.setContent(`<!doctype html><meta charset="utf-8"><body style="margin:0"></body>`);
const cases = [];
for (const width of WIDTHS) {
  for (const text of texts) {
    const starts = await page.evaluate(
      ({ text, width, sans }) => {
        const p = document.createElement("p");
        p.style.cssText = `margin:0;width:${width}px;font:16px/24px ${sans};white-space:normal;word-break:normal;overflow-wrap:normal`;
        p.textContent = text;
        document.body.replaceChildren(p);
        const node = p.firstChild;
        const out = [];
        let top = null;
        for (let i = 0; i < text.length; ) {
          const n = text.codePointAt(i) > 0xffff ? 2 : 1;
          const range = document.createRange();
          range.setStart(node, i);
          range.setEnd(node, i + n);
          const rect = range.getClientRects()[0];
          if (rect && !/\s/.test(text[i])) {
            if (top !== null && rect.top > top + 1) out.push(i);
            top = rect.top;
          }
          i += n;
        }
        return out;
      },
      { text, width, sans: SANS },
    );
    cases.push({ text, width, starts: starts.map((i) => Buffer.byteLength(text.slice(0, i))) });
  }
}
writeFileSync(output, `{\n "chromium": ${JSON.stringify(browser.version())},\n "cases": [\n${cases.map((c) => `  ${JSON.stringify(c)}`).join(",\n")}\n ]\n}\n`);
console.log(`${cases.length} cases`);
await browser.close();
