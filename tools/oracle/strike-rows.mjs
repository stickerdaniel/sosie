import { readFileSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { launch, newPage, FIXED_CLOCK, LAUNCH_ARGS } from "./lib.mjs";

const { PNG } = createRequire("/oracle/package.json")("pngjs");

const SANS = `"Mona Sans VF", -apple-system, BlinkMacSystemFont, "Segoe UI", "Noto Sans", Helvetica, Arial, sans-serif, "Apple Color Emoji", "Segoe UI Emoji"`;
const MONO = `ui-monospace, SFMono-Regular, "SF Mono", Menlo, Consolas, "Liberation Mono", monospace`;

const CSS = `
body{margin:0;background:#fff;color:#1f2328;font-family:${SANS}}
.case{position:absolute;left:10px;white-space:nowrap}
.case p{margin:0;line-height:1.5}
.case code{font-family:${MONO};font-size:85%;padding:.2em .4em;margin:0;border-radius:6px;background-color:#818b981f}
.case del code{text-decoration:inherit}
`;
const PAGE_ROWS = 12000;
const fontSize = (scale) => Math.fround(14 * Math.fround(scale));
const caseRows = (scale) => Math.ceil(14 * scale * 1.5) + 12;

async function capturePage(browser, dpr, cases, bodies) {
  let top = 20;
  const placed = cases.flatMap((c) =>
    ["span", c.tag].map((t) => {
      const at = { ...c, t, top: top + c.page_y };
      top += caseRows(c.scale);
      return at;
    }),
  );
  const { context, page } = await newPage(browser, { width: 400, height: Math.ceil(top + 20), dpr });
  const html = placed.map((c) => `<div class="case" style="top:${c.top}px;font-size:${fontSize(c.scale)}px">${bodies[c.body].replaceAll("TAG", c.t)}</div>`).join("");
  await page.setContent(`<!doctype html><html lang="en"><head><meta charset="utf-8"><style>${CSS}</style></head><body>${html}</body></html>`);
  await page.evaluate(() => document.fonts.ready);
  const png = PNG.sync.read(await page.screenshot({ fullPage: true }));
  await context.close();
  const delta = (x, ya, yb) => {
    const i = (ya * png.width + x) * 4;
    const j = (yb * png.width + x) * 4;
    return Math.max(Math.abs(png.data[i] - png.data[j]), Math.abs(png.data[i + 1] - png.data[j + 1]), Math.abs(png.data[i + 2] - png.data[j + 2]));
  };
  const out = [];
  for (let i = 0; i < placed.length; i += 2) {
    const plain = placed[i];
    const struck = placed[i + 1];
    const ya = Math.round(plain.top * dpr);
    const yb = Math.round(struck.top * dpr);
    const strong = [];
    for (let r = 0; r < (caseRows(plain.scale) - 1) * dpr; r++) {
      let big = 0;
      for (let x = 0; x < png.width; x++) if (delta(x, ya + r, yb + r) > 64) big++;
      if (big >= 3) strong.push(r);
    }
    out.push({ scale: plain.scale, dpr, page_y: plain.page_y, body: plain.body, tag: plain.tag, strong });
  }
  return out;
}

const [input, output] = process.argv.slice(2);
if (!input || !output) {
  console.error("usage: strike-rows.mjs <cases.json> <out.json>");
  process.exit(2);
}
const spec = JSON.parse(readFileSync(input, "utf8"));
const browser = await launch();
const out = [];
for (const [dpr, phases] of Object.entries(spec.phases)) {
  let batch = [];
  let rows = 0;
  for (const scale of spec.scales) for (const page_y of phases) for (const body of Object.keys(spec.bodies)) for (const tag of spec.tags) {
    const h = 2 * caseRows(scale) * Number(dpr);
    if (rows + h > PAGE_ROWS) {
      out.push(...(await capturePage(browser, Number(dpr), batch, spec.bodies)));
      batch = [];
      rows = 0;
    }
    batch.push({ scale, page_y, body, tag });
    rows += h;
  }
  out.push(...(await capturePage(browser, Number(dpr), batch, spec.bodies)));
}
const version = browser.version();
await browser.close();
writeFileSync(output, JSON.stringify(out) + "\n");
console.log(JSON.stringify({ mode: "strike", input, cases: out.length, dpr: Object.keys(spec.phases).map(Number), browser: version, clock: FIXED_CLOCK.toISOString(), args: LAUNCH_ARGS }));
