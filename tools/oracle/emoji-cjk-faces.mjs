import { readFileSync, writeFileSync } from "node:fs";
import { launch, newPage } from "./lib.mjs";

const SANS = `"Mona Sans VF", -apple-system, BlinkMacSystemFont, "Segoe UI", "Noto Sans", Helvetica, Arial, sans-serif, "Apple Color Emoji", "Segoe UI Emoji"`;
const MONO = `ui-monospace, SFMono-Regular, "SF Mono", Menlo, Consolas, "Liberation Mono", monospace`;

const [table, output] = process.argv.slice(2);
const points = [...readFileSync(table, "utf8").matchAll(/'\\u\{([0-9a-f]+)\}'\.\.='\\u\{([0-9a-f]+)\}'/g)].flatMap(([, from, to]) =>
  Array.from({ length: parseInt(to, 16) - parseInt(from, 16) + 1 }, (_, i) => String.fromCodePoint(parseInt(from, 16) + i)),
);
const texts = points.flatMap((c) => [c, `${c}\u{fe0e}`, `${c}\u{fe0f}`]).concat(["\u{261d}\u{1f3fd}"]);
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
  rows.push({ text, stack: stack === SANS ? "sans" : "mono", families: fonts.map((f) => f.familyName) });
}
await browser.close();
writeFileSync(output, `${JSON.stringify({ sans: SANS, mono: MONO, rows }, null, 1)}\n`);
console.log(`${rows.length} rows`);
