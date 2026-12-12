import { readFileSync, writeFileSync } from "node:fs";
import { launch, newPage } from "./lib.mjs";

const SANS = `"Mona Sans VF", -apple-system, BlinkMacSystemFont, "Segoe UI", "Noto Sans", Helvetica, Arial, sans-serif, "Apple Color Emoji", "Segoe UI Emoji"`;
const [fixture, image] = process.argv.slice(2);
const capture = JSON.parse(readFileSync(fixture, "utf8"));

const browser = await launch();
const { page } = await newPage(browser, { width: 800, height: 600, dpr: 1 });
await page.setContent(`<!doctype html><meta charset="utf-8"><body style="margin:0"></body>`);
const lines = await page.evaluate(
  ({ cases, sans }) =>
    cases.map(({ text, width }) => {
      const p = document.createElement("p");
      p.style.cssText = `margin:0;width:${width}px;font:14px/21px ${sans};white-space:normal;word-break:normal;overflow-wrap:anywhere`;
      p.textContent = text;
      document.body.replaceChildren(p);
      const node = p.firstChild;
      const out = [];
      let top = null;
      let i = 0;
      for (const ch of text) {
        const range = document.createRange();
        range.setStart(node, i);
        range.setEnd(node, i + ch.length);
        i += ch.length;
        const rect = [...range.getClientRects()].find((r) => r.width > 0 || r.height > 0);
        if (rect && (top === null || rect.top > top + 1)) {
          out.push("");
          top = rect.top;
        }
        if (out.length === 0) out.push("");
        out[out.length - 1] += ch;
      }
      return out.map((line) => line.trimEnd()).filter((line) => line !== "");
    }),
  { cases: capture.cases, sans: SANS },
);
const changed = capture.cases.filter((c, n) => JSON.stringify(c.lines) !== JSON.stringify(lines[n])).length;
capture.chromium = browser.version();
capture.source = capture.source.replace(/^sosie-ref:\w+/, image);
capture.cases = capture.cases.map((c, n) => ({ ...c, lines: lines[n] }));
writeFileSync(fixture, `${JSON.stringify(capture, null, 1)}\n`);
console.log(`${capture.cases.length} cases, ${changed} changed`);
await browser.close();
