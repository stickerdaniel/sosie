import { writeFileSync } from "node:fs";
import { launch, newPage } from "./lib.mjs";

const STACKS = {
  sans: `"Mona Sans VF", -apple-system, BlinkMacSystemFont, "Segoe UI", "Noto Sans", Helvetica, Arial, sans-serif, "Apple Color Emoji", "Segoe UI Emoji"`,
  mono: `ui-monospace, SFMono-Regular, "SF Mono", Menlo, Consolas, "Liberation Mono", monospace`,
};
const BASES = [..."a1−→■①☺♥✔։中कก", "👍", "👨", "🇩🇪", "⚠️", "1️⃣", "👍🏽"];
const MARKS = [0x300, 0x301, 0x302, 0x20d0, 0x20dd, 0x20e3, 0x93c, 0x5b0, 0x64b, 0x3099];
const PAIRS = [[0x301, 0x300], [0x300, 0x301], [0x301, 0x20d0], [0x20d0, 0x301], [0x20dd, 0x301], [0x200d, 0x301]];
const NEAR = ["বাংলা", "ქართ", "漢", "abc", "عربي"];
const marked = (base, marks) => base + String.fromCodePoint(...marks);
const SHARED = ["−\u0300", "−\u0302", "→\u0301", "1\u20dd", "1\u20d0", "։", "։\u0301", "։\u0308", "꣱", "👍\u0301", "👍\u20d0"];
const JOINED = ["👨\u0301\u200d👩", "👨\u20d0\u200d👩", "👨\u200d\u0301👩", "👨\u200d👩\u0301", "👨\u200d👩\u0301\u200d👧", "👨\u0301\u0302\u200d👩", "👍\u0301🏽", "👍\u20d0🏽"];
const CUT = [
  ...["👍", "👨", "⚠", "👍🏽", "⚠️"].map((base) => marked(base, [0x20e0])),
  ...["👍", "1", "⚠"].flatMap((base) => [0x301, 0x20d0, 0x20dd].map((mark) => marked(base, [0xfe0e, mark]))),
  "👍\u20e0\u0301", "👍\ufe0e", "🇩\u0301🇪", "🚶\u0301\u200d➡", "🚶\u200d➡\u0301", "👨\u0301\u200d❤\ufe0f", "ب\ua8f1ب", "عربي\ua8f1عربي",
];
const SHARING = [0x951, 0x1cd0, 0x1cd1, 0x3099].flatMap((mark) =>
  ["*", "*عربي", "**عربي", "* عربي", "عربي*عربي", "عربي*हिंदी", "عربي *عربي", "*abc", "abc *हिंदी", "*漢"].map((text) => text.replaceAll("*", String.fromCodePoint(mark))),
);
const STYLED = ["−\u0300", "→\u0301", "1\u20dd", "ა։", "👍\u20d0", "👍\u0301\u20d0", "👨\u0301\u200d👩"];
const TEXTS = [
  ...BASES,
  ...BASES.flatMap((base) => MARKS.map((mark) => marked(base, [mark]))),
  ...["1", "−", "→", "👍", "👨", "a"].flatMap((base) => PAIRS.map((pair) => marked(base, pair))),
  ...SHARED.flatMap((text) => NEAR.flatMap((near) => [text + near, near + text])),
  ...JOINED,
  ...CUT,
  ...SHARING,
  "\u064babc",
  "\u064bعربي",
  "عربي \u064b",
  "عربي \u064bعربي",
  "عربي \u0670عربي",
  "שלום \u064bשלום",
  "שלום \u0951שלום",
];

const [output] = process.argv.slice(2);
if (!output) {
  console.error("usage: mark-faces.mjs <out.json>");
  process.exit(2);
}
const cells = Object.keys(STACKS).flatMap((stack) => [
  ...TEXTS.map((text) => ({ text, stack, style: "400" })),
  ...["700", "italic 400"].flatMap((style) => STYLED.map((text) => ({ text, stack, style }))),
]);
const browser = await launch();
const { page } = await newPage(browser, { width: 400, height: 400 });
await page.setContent(`<!doctype html><html lang="en"><meta charset="utf-8"><body></body></html>`);
const widths = await page.evaluate(
  ([cells, stacks]) =>
    cells
      .map(({ text, stack, style }) => {
        const paragraph = document.createElement("div");
        const span = document.createElement("span");
        span.style.cssText = `font:${style} 14px ${stacks[stack]};white-space:pre`;
        span.textContent = text;
        paragraph.append(span);
        document.body.append(paragraph);
        return span;
      })
      .map((span) => span.getBoundingClientRect().width),
  [cells, STACKS],
);
const cdp = await page.context().newCDPSession(page);
await cdp.send("DOM.enable");
await cdp.send("CSS.enable");
const { root } = await cdp.send("DOM.getDocument");
const { nodeIds } = await cdp.send("DOM.querySelectorAll", { nodeId: root.nodeId, selector: "span" });
const rows = [];
for (const [i, nodeId] of nodeIds.entries()) {
  const { fonts } = await cdp.send("CSS.getPlatformFontsForNode", { nodeId });
  rows.push({ ...cells[i], faces: fonts.map((f) => f.postScriptName).sort(), width: widths[i] });
}
const chromium = browser.version();
await browser.close();
writeFileSync(output, `{\n  "chromium": ${JSON.stringify(chromium)},\n  "rows": [\n${rows.map((r) => `    ${JSON.stringify(r)}`).join(",\n")}\n  ]\n}\n`);
console.log(`${rows.length} rows`);
