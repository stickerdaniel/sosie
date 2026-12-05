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
`;
const PAGE_ROWS = 12000;
const fontSize = (scale) => Math.fround(14 * Math.fround(scale));

function ink(png, top, height) {
  const rows = [];
  for (let r = 0; r < height; r++) {
    const y = top + r;
    for (let x = 0; x < png.width; x++) {
      const i = (y * png.width + x) * 4;
      if (png.data[i] !== 255 || png.data[i + 1] !== 255 || png.data[i + 2] !== 255) {
        rows.push(r);
        break;
      }
    }
  }
  return rows.length ? [rows[0], rows[rows.length - 1]] : null;
}

async function capturePage(browser, dpr, cases, bodies) {
  let top = 20;
  const placed = cases.map((c) => {
    const at = { ...c, top: top + c.page_y };
    top += Math.ceil(14 * c.scale * 1.5) + 12;
    return at;
  });
  const { context, page } = await newPage(browser, { width: 400, height: Math.ceil(top + 20), dpr });
  const html = placed.map((c) => `<div class="case" style="top:${c.top}px;font-size:${fontSize(c.scale)}px">${bodies[c.body]}</div>`).join("");
  await page.setContent(`<!doctype html><html lang="en"><head><meta charset="utf-8"><style>${CSS}</style></head><body>${html}</body></html>`);
  await page.evaluate(() => document.fonts.ready);
  const widths = await page.evaluate(() =>
    [...document.querySelectorAll(".case p")].map((p) => {
      const range = document.createRange();
      range.selectNodeContents(p);
      return range.getBoundingClientRect().width;
    }),
  );
  const png = PNG.sync.read(await page.screenshot({ fullPage: true }));
  await context.close();
  return placed.map((c, i) => {
    const rows = ink(png, Math.round(c.top * dpr), Math.ceil(14 * c.scale * 1.5 * dpr) + 2);
    if (!rows) throw new Error(`no ink for ${JSON.stringify(c)}`);
    return { scale: c.scale, dpr, page_y: c.page_y, body: c.body, rows, width: widths[i] };
  });
}

const [input, output] = process.argv.slice(2);
if (!input || !output) {
  console.error("usage: text-rows.mjs <cases.json> <out.json>");
  process.exit(2);
}
const spec = JSON.parse(readFileSync(input, "utf8"));
const browser = await launch();
const out = [];
for (const [dpr, phases] of Object.entries(spec.phases)) {
  let batch = [];
  let rows = 0;
  for (const scale of spec.scales) for (const page_y of phases) for (const body of Object.keys(spec.bodies)) {
    const h = (Math.ceil(14 * scale * 1.5) + 12) * Number(dpr);
    if (rows + h > PAGE_ROWS) {
      out.push(...(await capturePage(browser, Number(dpr), batch, spec.bodies)));
      batch = [];
      rows = 0;
    }
    batch.push({ scale, page_y, body });
    rows += h;
  }
  out.push(...(await capturePage(browser, Number(dpr), batch, spec.bodies)));
}
const version = browser.version();
await browser.close();
writeFileSync(output, JSON.stringify(out) + "\n");
console.log(JSON.stringify({ mode: "rows", input, cases: out.length, dpr: Object.keys(spec.phases).map(Number), browser: version, clock: FIXED_CLOCK.toISOString(), args: LAUNCH_ARGS }));
