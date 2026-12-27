import { readFileSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { clipScrollers, launch, newPage, steady, visit } from "./lib.mjs";

const { PNG } = createRequire("/oracle/package.json")("pngjs");
const FIXTURE = process.argv[2];
const DPR = 2;
const MARKER_COLUMNS = 12;
const SETTLE_MS = 1500;
const ATTEMPTS = 4;
const STABLE_MS = 500;
const SURFACES = [
  ["issue", "https://github.com/stickerdaniel/sosie-canary/issues/16", { id: 7429798165, surface: "comment" }],
  ["pull", "https://github.com/stickerdaniel/sosie-canary/pull/17", { id: 7429804194, surface: "comment" }],
  ["description", "https://github.com/stickerdaniel/sosie-canary/pull/17", { id: 6805170584, surface: "description" }],
];
const VARIANTS = [["light", 390], ["light", 800], ["dark", 390], ["dark", 800]];

function place({ id, surface, html }) {
  const root = surface === "description" ? document.getElementById(`issue-${id}`) ?? document.querySelector('[data-testid="issue-body"]') : document.getElementById(`issuecomment-${id}`);
  const box = surface === "description" ? root : root?.closest(".react-issue-comment, .timeline-comment, .js-timeline-item") ?? root;
  const body = box && [...box.querySelectorAll(".markdown-body")].find((e) => !e.querySelector(".markdown-body"));
  if (!body) return false;
  document.querySelectorAll("[data-details]").forEach((e) => e.removeAttribute("data-details"));
  body.setAttribute("data-details", "");
  if (html !== null) body.innerHTML = html;
  return true;
}

function measure(columns) {
  const body = document.querySelector("[data-details]");
  if (!body) return null;
  const cs = getComputedStyle(body);
  const r = body.getBoundingClientRect();
  const px = (v) => parseFloat(v) || 0;
  const left = r.left + px(cs.borderLeftWidth) + px(cs.paddingLeft);
  const top = r.top + px(cs.borderTopWidth) + px(cs.paddingTop);
  const f = (v) => +v.toFixed(3);
  const rel = (q) => ({ x: f(q.left - left), y: f(q.top - top), w: f(q.width), h: f(q.height) });
  const rgb = (c) => c.match(/\d+/g).slice(0, 3).map(Number);
  const hidden = (el) => {
    for (let d = el.parentElement?.closest("details:not([open])"); d; d = d.parentElement?.closest("details:not([open])")) {
      const s = d.querySelector(":scope > summary");
      if (!(s && (s === el || s.contains(el)))) return true;
    }
    return false;
  };
  const lines = (el) => {
    const range = document.createRange();
    const out = [];
    const walker = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
    for (let n = walker.nextNode(); n; n = walker.nextNode()) {
      for (const { segment, index } of new Intl.Segmenter(undefined, { granularity: "grapheme" }).segment(n.data)) {
        if (/^\s+$/.test(segment)) continue;
        range.setStart(n, index);
        range.setEnd(n, index + segment.length);
        const q = range.getClientRects()[0];
        if (!q) continue;
        const mid = (q.top + q.bottom) / 2;
        let line = out.find((l) => mid > l.top && mid < l.bottom);
        if (!line) out.push((line = { top: q.top, bottom: q.bottom, left: q.left, right: q.right, text: "" }));
        line.left = Math.min(line.left, q.left);
        line.right = Math.max(line.right, q.right);
        line.text += segment;
      }
    }
    return out.map((l) => ({ text: l.text, x: f(l.left - left), w: f(l.right - l.left) }));
  };
  const firstLine = (el) => {
    const walker = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
    for (let n = walker.nextNode(); n; n = walker.nextNode()) {
      const at = n.data.search(/\S/);
      if (at < 0) continue;
      const range = document.createRange();
      range.setStart(n, at);
      range.setEnd(n, at + 1);
      const q = range.getClientRects()[0];
      const box = el.getBoundingClientRect();
      if (q) return (q.left - box.left < columns ? q.top : q.bottom) - box.top;
    }
    return px(getComputedStyle(el).lineHeight);
  };
  const blocks = [...body.querySelectorAll("p,h1,h2,h3,h4,h5,h6,ul,ol,li,blockquote,hr,pre,div.highlight,table,details,summary")]
    .map((el) => ({ tag: el.tagName.toLowerCase(), ...rel(el.getBoundingClientRect()) }));
  const summaries = [...body.querySelectorAll("details > summary:first-of-type")]
    .filter((s) => !hidden(s))
    .map((s) => ({ rect: rel(s.getBoundingClientRect()), line: firstLine(s), color: rgb(getComputedStyle(s, "::marker").color), lines: lines(s) }));
  return { bodyWidth: f(r.width - px(cs.paddingLeft) - px(cs.paddingRight)), height: f(r.height - px(cs.paddingTop) - px(cs.paddingBottom)), page: { x: left + scrollX, y: top + scrollY }, blocks, summaries };
}

function marker(png, page, s) {
  const x0 = Math.round((page.x + s.rect.x) * DPR);
  const y0 = Math.round((page.y + s.rect.y) * DPR);
  const w = MARKER_COLUMNS * DPR;
  const h = Math.round(Math.min(s.rect.h, s.line) * DPR);
  const at = (x, y) => [0, 1, 2].map((k) => png.data[((y0 + y) * png.width + x0 + x) * 4 + k]);
  const counts = new Map();
  for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) {
    const key = at(x, y).join();
    counts.set(key, (counts.get(key) ?? 0) + 1);
  }
  const bg = [...counts].sort((a, b) => b[1] - a[1])[0][0].split(",").map(Number);
  const span = s.color.map((c, k) => c - bg[k]);
  const norm = span.reduce((t, v) => t + v * v, 0);
  let area = 0, cx = 0, cy = 0, box = null;
  for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) {
    const p = at(x, y);
    const c = Math.min(1, Math.max(0, p.reduce((t, v, k) => t + (v - bg[k]) * span[k], 0) / norm));
    if (c <= 0.05) continue;
    area += c;
    cx += c * (x + 0.5);
    cy += c * (y + 0.5);
    box ??= [x, y, x, y];
    box = [Math.min(box[0], x), Math.min(box[1], y), Math.max(box[2], x), Math.max(box[3], y)];
  }
  const css = (v) => +(v / DPR).toFixed(3);
  return { x: css(box[0]), y: css(box[1]), w: css(box[2] - box[0] + 1), h: css(box[3] - box[1] + 1), area: +(area / DPR / DPR).toFixed(3), cx: css(cx / area), cy: css(cy / area), rows: css(h) };
}

const fixture = JSON.parse(readFileSync(FIXTURE, "utf8"));
const browser = await launch();
for (const c of fixture.cases) c.github = {};
for (const [surface, url, target] of SURFACES) {
  for (const [theme, width] of VARIANTS) {
    const variant = `${theme}-${width}`;
    const { context, page } = await newPage(browser, { width, height: 900, dpr: DPR, theme });
    await visit(page, url);
    await page.evaluate(() => document.fonts.ready);
    await page.waitForFunction(place, { ...target, html: null }, { timeout: 60000 });
    await page.waitForTimeout(SETTLE_MS);
    await page.mouse.move(0, 0);
    await steady(page);
    for (const c of fixture.cases) {
      let read = null;
      let png = null;
      for (let attempt = 1; !read; attempt++) {
        if (attempt > ATTEMPTS) throw new Error(`${surface} ${variant} ${c.key}: the page kept replacing the body`);
        if (!(await page.evaluate(place, { ...target, html: c.bodyHtml }))) throw new Error(`${surface} ${variant}: no markdown-body`);
        await clipScrollers(page);
        const first = await page.evaluate(measure, MARKER_COLUMNS);
        await page.waitForTimeout(STABLE_MS);
        const shot = await page.screenshot({ fullPage: true, animations: "disabled", caret: "hide" });
        const last = await page.evaluate(measure, MARKER_COLUMNS);
        if (first && JSON.stringify(first) === JSON.stringify(last)) {
          read = last;
          png = PNG.sync.read(shot);
        } else await page.waitForTimeout(SETTLE_MS);
      }
      const { page: at, ...geo } = read;
      for (const s of geo.summaries) {
        s.marker = marker(png, at, s);
        delete s.line;
      }
      (c.github[surface] ??= {})[variant] = { pageY: +(at.y % 1).toFixed(3), ...geo };
      console.error(`${surface} ${variant} ${c.key} ${geo.height}`);
    }
    await context.close();
  }
}
fixture.browser = browser.version();
fixture.recorded = new Date().toISOString().slice(0, 10);
await browser.close();
writeFileSync(FIXTURE, `${JSON.stringify(fixture, null, 1)}\n`);
