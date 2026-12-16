import { writeFileSync } from "node:fs";
import { launch, newPage } from "./lib.mjs";

const SANS = `"Mona Sans VF", -apple-system, BlinkMacSystemFont, "Segoe UI", "Noto Sans", Helvetica, Arial, sans-serif, "Apple Color Emoji", "Segoe UI Emoji"`;
const WIDTH = 40;
const TEXT = "การตัดคำภาษาไทยในการแสดงผลเอกสารรายงานข้อผิดพลาดเกี่ยวกับการแบ่งคำภาษาไทย";

const browser = await launch();
const { page } = await newPage(browser, { width: 800, height: 600, dpr: 1 });
await page.setContent(`<!doctype html><meta charset="utf-8"><body style="margin:0"></body>`);
const lines = await page.evaluate(
  ({ text, width, sans }) => {
    const p = document.createElement("p");
    p.style.cssText = `margin:0;width:${width}px;font:14px/21px ${sans};white-space:normal;word-break:normal;overflow-wrap:anywhere`;
    p.textContent = text;
    document.body.replaceChildren(p);
    const node = p.firstChild;
    const out = [];
    let top = null;
    for (let i = 0; i < text.length; i++) {
      const range = document.createRange();
      range.setStart(node, i);
      range.setEnd(node, i + 1);
      const rect = range.getClientRects()[0];
      if (!rect) {
        out[out.length - 1] += text[i];
        continue;
      }
      if (top === null || rect.top > top + 1) out.push("");
      top = rect.top;
      out[out.length - 1] += text[i];
    }
    return out;
  },
  { text: TEXT, width: WIDTH, sans: SANS },
);
const capture = { chromium: browser.version(), font: "GitHub's comment stack at 14 px on 21 px lines", width: WIDTH, text: TEXT, overflow: "anywhere", lines };
writeFileSync(process.argv[2], `${JSON.stringify(capture, null, 1)}\n`);
console.log(`${lines.length} lines`);
await browser.close();
