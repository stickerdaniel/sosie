import { writeFileSync } from "node:fs";
import { launch, newPage } from "./lib.mjs";

const SANS = `"Mona Sans VF", -apple-system, BlinkMacSystemFont, "Segoe UI", "Noto Sans", Helvetica, Arial, sans-serif, "Apple Color Emoji", "Segoe UI Emoji"`;
const MONO = `ui-monospace, SFMono-Regular, "SF Mono", Menlo, Consolas, "Liberation Mono", monospace`;
const BLOCKS = [
  [0x0530, 0x058f],
  [0x0900, 0x097f],
  [0x0980, 0x09ff],
  [0x0b80, 0x0bff],
  [0x0e00, 0x0e7f],
  [0x0e80, 0x0eff],
  [0x10a0, 0x10ff],
  [0x1780, 0x17ff],
  [0x19e0, 0x19ff],
  [0x1c90, 0x1cbf],
  [0x1cd0, 0x1cff],
  [0x2d00, 0x2d2f],
  [0xa8e0, 0xa8ff],
];
const WORDS = ["हिंदी", "বাংলা", "தமிழ்", "ไทย", "ລາວ", "ខ្មែរ", "ქართული", "Հայերեն", "abc"];
const SHARED = ["।", "॥", "॑", "॒", "᳚", "ꣳ", "৳", "฿", "៛", "։", "჻", "₹"];
const MIXED = ["हिंदी ।", "।हिंदी", "। हिंदी", "हिंदी, ।", "हिंदी।a।", "(।)हिंदी", "हिंदी (।)", "a। हिंदी", "বাংলা হিংদী।", "हिंदी বাংলা।", "தமிழ் ।", "ქართ։ქართ", "։ქართ", "हिं‍दी।", "क्षत्रिय ज्ञान श्री द्व", "ক্ষ্ম র্ক ক্র", "ស្ត្រី ក្រុម"];

const assigned = /\p{Assigned}/u;
const texts = [];
for (const [from, to] of BLOCKS) {
  for (let cp = from; cp <= to; cp++) {
    const c = String.fromCodePoint(cp);
    if (assigned.test(c) && !/\p{Cc}|\p{Cf}/u.test(c)) texts.push(c);
  }
}
for (const c of SHARED) for (const word of WORDS) texts.push(`${word}${c}${word}`, `${word}${c}`, `${c}${word}`);
texts.push(...WORDS, ...MIXED);

const escape = (text) => text.replace(/&/g, "&amp;").replace(/</g, "&lt;");
const cells = texts.flatMap((text) => [SANS, MONO].map((stack) => ({ text, stack })));
const browser = await launch();
const { page } = await newPage(browser, { width: 400, height: 400, dpr: 1 });
await page.setContent(
  `<!doctype html><meta charset="utf-8"><body>${cells
    .map(({ text, stack }, i) => `<p id="c${i}" style="margin:0;font:14px ${stack.replace(/"/g, "&quot;")}">${escape(text)}</p>`)
    .join("")}</body>`,
);
const cdp = await page.context().newCDPSession(page);
await cdp.send("DOM.enable");
await cdp.send("CSS.enable");
const { root } = await cdp.send("DOM.getDocument");
const rows = [];
for (const [i, { text, stack }] of cells.entries()) {
  const { nodeId } = await cdp.send("DOM.querySelector", { nodeId: root.nodeId, selector: `#c${i}` });
  const { fonts } = await cdp.send("CSS.getPlatformFontsForNode", { nodeId });
  rows.push({ text, stack: stack === SANS ? "sans" : "mono", families: fonts.map((f) => f.familyName).sort() });
}
await browser.close();
writeFileSync(process.argv[2], `${JSON.stringify({ sans: SANS, mono: MONO, rows }, null, 1)}\n`);
console.log(`${rows.length} rows`);
