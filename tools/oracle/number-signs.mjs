import { writeFileSync } from "node:fs";
import { launch, newPage } from "./lib.mjs";

const SANS = `"Mona Sans VF", -apple-system, BlinkMacSystemFont, "Segoe UI", "Noto Sans", Helvetica, Arial, sans-serif, "Apple Color Emoji", "Segoe UI Emoji"`;
const SIGNS = ["−", "±", "€", "£", "°", "‰", "№", "¢", "∓"];
const BETWEEN = ["", "/", ".", ",", ":", ";", "//", "/.", ")", "]", "}", "）", "/)", "))", "%", "!", "-", "–", "⁄", "·"];
const HEADS = ["5", "a", "5a", "a5"];
const TAILS = ["7", "7 ж"];
const MORE = ["+620/−7", "(+620/−7),", "1/2/−3", "/−7", "−7/−8", "5\u{301}/−7", "5/\u{301}−7", "\u{665}/−7", "5/−7/€3", "5/−a", "5/−", "a.−7"];

const [output] = process.argv.slice(2);
if (!output) {
  console.error("usage: number-signs.mjs <out.json>");
  process.exit(2);
}
const texts = SIGNS.flatMap((sign) => BETWEEN.flatMap((between) => HEADS.flatMap((head) => TAILS.map((tail) => `${head}${between}${sign}${tail}`)))).concat(MORE);
const browser = await launch();
const { page } = await newPage(browser, { width: 800, height: 600, dpr: 2 });
await page.setContent(`<!doctype html><html lang="en"><meta charset="utf-8"><body></body></html>`);
const rows = await page.evaluate(
  ([texts, font]) => {
    const bytes = new TextEncoder();
    return texts.map((text) => {
      const p = document.createElement("p");
      p.style.cssText = `margin:0;width:1px;font:14px/20px ${font}`;
      p.textContent = text;
      document.body.append(p);
      const breaks = [];
      let last;
      let at = 0;
      for (const { segment } of new Intl.Segmenter("en", { granularity: "grapheme" }).segment(text)) {
        if (segment !== " ") {
          const range = document.createRange();
          range.setStart(p.firstChild, at);
          range.setEnd(p.firstChild, at + segment.length);
          const { y } = range.getBoundingClientRect();
          if (last !== undefined && y > last + 5) breaks.push(bytes.encode(text.slice(0, at)).length);
          last = y;
        }
        at += segment.length;
      }
      p.remove();
      return { text, starts: breaks };
    });
  },
  [texts, SANS],
);
const chromium = browser.version();
await browser.close();
writeFileSync(output, `{\n  "chromium": ${JSON.stringify(chromium)},\n  "cases": [\n${rows.map((r) => `    ${JSON.stringify(r)}`).join(",\n")}\n  ]\n}\n`);
console.log(`${rows.length} texts`);
