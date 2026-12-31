import { writeFileSync } from "node:fs";
import { launch, newPage } from "./lib.mjs";

const REGIONS = ["JP", "KR", "SC", "TC", "HK"];
const NAMES = ["Sans", "Sans Mono"].flatMap((kind) => REGIONS.map((region) => `Noto ${kind} CJK ${region}`));
const TEXTS = ["page so more people", "AVATAR To 0123", "漢字 骨直", "あア", "한국어", "a漢b", "（a）·「b」", "→ ✓ ① −", "عربي", "x\u0302", "…—“a”", "№ ½ €", "Straße Ωж"];
const STACKS = [
  ...NAMES.map((name) => ({ name, stack: `"${name}", "Noto Sans"`, texts: TEXTS })),
  ...["Noto Sans CJK", "Noto Sans SC", "Noto Sans CJK SC Regular"].map((name) => ({ name, stack: `"${name}", "Noto Sans"`, texts: TEXTS.slice(0, 1) })),
  { name: "Noto Sans CJK SC", stack: `"Noto Sans", "Noto Sans CJK SC"`, texts: TEXTS },
  { name: "noto sans cjk sc", stack: `noto sans cjk sc, monospace`, texts: TEXTS },
];
const SIGNS = "（）「」、。，．：；！？・·“”‘’…()a";

const [output] = process.argv.slice(2);
if (!output) {
  console.error("usage: cjk-names.mjs <out.json>");
  process.exit(2);
}
const cells = STACKS.flatMap(({ stack, texts }) => ["400", "500"].flatMap((style) => texts.map((text) => ({ text, stack, style }))));
const browser = await launch();
const { page } = await newPage(browser, { width: 400, height: 400 });
await page.setContent(`<!doctype html><html lang="en"><meta charset="utf-8"><body></body></html>`);
const { widths, pairs } = await page.evaluate(
  ([cells, names, signs]) => {
    const draw = (style, stack, text) => {
      const line = document.createElement("div");
      const span = document.createElement("span");
      span.style.cssText = `font:${style} 16px ${stack};white-space:pre`;
      span.textContent = text;
      line.append(span);
      document.body.append(line);
      return span;
    };
    const width = (span) => span.getBoundingClientRect().width;
    const widths = cells.map(({ text, stack, style }) => draw(style, stack, text)).map(width);
    const pair = (name) => signs.flatMap((first) => signs.map((second) => width(draw("400", `"${name}"`, `漢${first}${second}漢`))));
    const pairs = Object.fromEntries(names.map((name) => [name, pair(name)]));
    return { widths, pairs };
  },
  [cells, NAMES, [...SIGNS]],
);
const cdp = await page.context().newCDPSession(page);
await cdp.send("DOM.enable");
await cdp.send("CSS.enable");
const { root } = await cdp.send("DOM.getDocument");
const { nodeIds } = await cdp.send("DOM.querySelectorAll", { nodeId: root.nodeId, selector: "span" });
const rows = [];
for (const [i, cell] of cells.entries()) {
  const { fonts } = await cdp.send("CSS.getPlatformFontsForNode", { nodeId: nodeIds[i] });
  rows.push({ ...cell, faces: fonts.map((f) => f.postScriptName).sort(), width: widths[i] });
}
const chromium = browser.version();
await browser.close();
const list = (rows) => rows.map((row) => `    ${row}`).join(",\n");
const matrix = Object.entries(pairs).map(([name, widths]) => `${JSON.stringify(name)}: ${JSON.stringify(widths)}`);
writeFileSync(
  output,
  `{\n  "chromium": ${JSON.stringify(chromium)},\n  "rows": [\n${list(rows.map((row) => JSON.stringify(row)))}\n  ],\n  "signs": ${JSON.stringify(SIGNS)},\n  "pairs": {\n${list(matrix)}\n  }\n}\n`,
);
console.log(`${rows.length} rows, ${matrix.length} names`);
