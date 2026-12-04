import { readFileSync, writeFileSync } from "node:fs";
import { launch, newPage, FIXED_CLOCK, LAUNCH_ARGS } from "./lib.mjs";

const MONO = `ui-monospace, SFMono-Regular, "SF Mono", Menlo, Consolas, "Liberation Mono", monospace`;

const FONTS = {
  mono: { family: MONO, size: 10, lineHeight: 80 },
  sans: { family: `"Noto Sans"`, size: 14, lineHeight: 80 },
};

const esc = (s) =>
  s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;").replace(/[\u0000-\u0008\u000b-\u001f]/g, (c) => `&#${c.charCodeAt(0)};`);

function fontCss(name) {
  const f = FONTS[name];
  return `font-family:${esc(f.family)};font-size:${f.size}px;line-height:${f.lineHeight}px;tab-size:1`;
}

function caseHtml(c) {
  const inlines = c.inlines
    .map((s, k) => {
      if (s.box) return `<span data-inline="${k}" style="display:inline-block;vertical-align:baseline;width:${s.box[0]}px;height:${s.box[1]}px"></span>`;
      const bg = c.background ? ";background:#0000ff" : "";
      return `<span data-inline="${k}" style="white-space:${s.ws}${bg}">${esc(s.t)}</span>`;
    })
    .join("");
  const dir = c.direction ?? "ltr";
  return `<div class="case" data-id="${c.id}" data-font="${c.font}" dir="${dir}" style="${fontCss(c.font)};width:${c.width}px;white-space:${c.strut};overflow-wrap:${c.wrap};word-break:normal">${inlines}</div>`;
}

function calibrationHtml(name) {
  return `<div class="cal" data-font="${name}" style="${fontCss(name)}"><span>x</span><span style="display:inline-block;width:0;height:0"></span></div>`;
}

function measure() {
  const ink = (s) => /[^\s\p{Cf}]|[\v\f]/u.test(s);
  const seg = new Intl.Segmenter(undefined, { granularity: "grapheme" });
  const ascent = {};
  for (const cal of document.querySelectorAll(".cal")) {
    const [text, mark] = cal.children;
    ascent[cal.dataset.font] = mark.getBoundingClientRect().bottom - text.getBoundingClientRect().top;
  }
  const out = [];
  for (const block of document.querySelectorAll(".case")) {
    const origin = block.getBoundingClientRect();
    const font = block.dataset.font;
    const glyphs = [];
    const boxes = [];
    const backgrounds = [];
    const range = document.createRange();
    for (const el of block.querySelectorAll("[data-inline]")) {
      const inline = Number(el.dataset.inline);
      if (el.style.display === "inline-block") {
        const r = el.getBoundingClientRect();
        boxes.push({ inline, x: r.left - origin.left, y: r.top - origin.top, w: r.width, h: r.height });
        continue;
      }
      if (el.style.background) {
        for (const r of el.getClientRects()) backgrounds.push({ inline, x0: r.left - origin.left, x1: r.right - origin.left, top: r.top - origin.top });
      }
      const node = el.firstChild;
      if (!node) continue;
      for (const { segment, index } of seg.segment(node.data)) {
        if (!ink(segment)) continue;
        range.setStart(node, index);
        range.setEnd(node, index + segment.length);
        const r = [...range.getClientRects()].find((q) => q.width > 1 / 64);
        if (!r) continue;
        glyphs.push({ inline, index, c: segment, x: r.left - origin.left, baseline: r.top - origin.top + ascent[font] });
      }
    }
    out.push({ id: block.dataset.id, height: origin.height, glyphs, boxes, backgrounds });
  }
  return out;
}

async function capture(casesPath, outPath, dpr) {
  const cases = JSON.parse(readFileSync(casesPath, "utf8"));
  const browser = await launch();
  const { page } = await newPage(browser, { width: 1000, height: 800, dpr });
  const body = [...Object.keys(FONTS).map(calibrationHtml), ...cases.map(caseHtml)].join("\n");
  await page.setContent(`<!DOCTYPE html><html lang="en"><head><meta charset="utf-8"><style>body{margin:0}.case,.cal{margin:0 0 8px 0}</style></head><body>${body}</body></html>`, { waitUntil: "load" });
  await page.evaluate(() => document.fonts.ready);
  const results = await page.evaluate(measure);
  const version = browser.version();
  await browser.close();
  writeFileSync(outPath, JSON.stringify(results, null, 1) + "\n");
  return { cases: results.length, dpr, browser: version };
}

const [input, output, dpr] = process.argv.slice(2);
if (!input || !output || !["1", "2"].includes(dpr)) {
  console.error("usage: inline-parity.mjs <cases.json> <out.json> <dpr 1|2>");
  process.exit(2);
}
const result = await capture(input, output, Number(dpr));
console.log(JSON.stringify({ mode: "inline", input, ...result, clock: FIXED_CLOCK.toISOString(), args: LAUNCH_ARGS }));
