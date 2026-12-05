import { createHash } from "node:crypto";
import { mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { createRequire } from "node:module";
import { BLOCKED_URLS, FIXED_CLOCK, LAUNCH_ARGS, launch, newPage, clipScrollers, visit } from "./lib.mjs";
import { moved } from "./moved.mjs";
import { key, redact } from "./media.mjs";
import { PROPS, RULES, readRules } from "./capture-rules.mjs";
import { installTasks } from "./tasks.mjs";

const { PNG } = createRequire("/oracle/package.json")("pngjs");
const [outDir, rulesOut] = process.argv.slice(2);
if (!outDir || outDir.startsWith("tests/golden")) {
  console.error("usage: pages.mjs <scratch-dir> [rules.json]");
  process.exit(2);
}

const DPR = 2;
const VARIANTS = [
  ["light", 390],
  ["light", 800],
  ["dark", 390],
  ["dark", 800],
];
const MASKS = ["clipboard-copy"];
const HYDRATION_TIMEOUT = 60000;
const ATTEMPTS = 4;
const RETRY_MS = 20000;
const sha = (b) => createHash("sha256").update(b).digest("hex");

const index = JSON.parse(readFileSync("tests/fixtures/github/index.json", "utf8")).markdown;
const fixtures = readdirSync("tests/fixtures/github/markdown")
  .filter((n) => n.endsWith(".json"))
  .map((n) => JSON.parse(readFileSync(`tests/fixtures/github/markdown/${n}`, "utf8")));
const pages = [...new Set(fixtures.map((f) => f.page.url))].map((url) => ({ url, kind: fixtures.find((f) => f.page.url === url).page.kind, fixtures: fixtures.filter((f) => f.page.url === url) }));

function hydration({ ids, ok }) {
  const problems = [];
  const labels = {};
  for (const id of ids) {
    const anchor = document.getElementById(`issuecomment-${id}`);
    if (!anchor) {
      problems.push(`${id}: not on the page`);
      continue;
    }
    const root = anchor.closest(".react-issue-comment, .timeline-comment, .js-timeline-item") ?? anchor;
    labels[id] = [];
    for (const t of root.querySelectorAll("relative-time")) {
      const drawn = t.shadowRoot ? t.shadowRoot.textContent.trim() : "";
      const fallback = t.textContent.trim();
      labels[id].push(drawn);
      if (!drawn) problems.push(`${id}: relative-time without drawn text`);
      else if (drawn === fallback) problems.push(`${id}: relative-time still draws its fallback "${fallback}"`);
    }
  }
  return ok ? problems.length === 0 : { problems, labels };
}

function pageRule(ids) {
  const forms = document.querySelectorAll("form.js-review-hidden-comment-ids").length;
  const onPage = [...document.querySelectorAll("[id^=issuecomment-]")].map((e) => e.id.slice(13)).filter((s) => /^\d+$/.test(s));
  return { forms, onPage: [...new Set(onPage)], missing: ids.filter((id) => !onPage.includes(String(id))) };
}

function bodyOf({ id, surface }) {
  if (surface === "description") {
    const root = document.getElementById(`issue-${id}`) ?? document.querySelector('[data-testid="issue-body"]');
    return [...root.querySelectorAll(".markdown-body")].find((e) => !e.querySelector(".markdown-body"));
  }
  const anchor = document.getElementById(`issuecomment-${id}`);
  const box = anchor.closest(".react-issue-comment, .timeline-comment, .js-timeline-item") ?? anchor;
  return [...box.querySelectorAll(".markdown-body")].find((e) => !e.querySelector(".markdown-body"));
}

function stale(fixtures) {
  const bodyOf = new Function(`return ${fixtures.bodyOf}`)();
  const T = window.sosieTasks;
  return fixtures.list
    .filter((f) => {
      const page = bodyOf(f);
      const body = page.querySelector("animated-image") ? page.cloneNode(true) : page;
      for (const player of body === page ? [] : body.querySelectorAll("animated-image")) player.replaceWith(player.querySelector('[data-target="animated-image.originalLink"]'));
      const want = document.createElement("template");
      want.innerHTML = f.html;
      const unhydrated = fixtures.kind === "issue" && body.querySelector(".contains-task-list") && !body.querySelector(".base-task-list-item");
      return unhydrated || T.shape(body) !== T.shape(want.content) || T.identity(body) !== T.identity(want.content);
    })
    .map(({ id }) => id);
}

function measure({ id, surface, masks, bodyOf: src }) {
  const T = window.sosieTasks;
  let body = new Function(`return ${src}`)()({ id, surface });
  const cs = getComputedStyle(body);
  const r = body.getBoundingClientRect();
  const px = (v) => parseFloat(v) || 0;
  const left = r.left + px(cs.borderLeftWidth) + px(cs.paddingLeft);
  const top = r.top + px(cs.borderTopWidth) + px(cs.paddingTop);
  const width = r.width - px(cs.borderLeftWidth) - px(cs.paddingLeft) - px(cs.borderRightWidth) - px(cs.paddingRight);
  const height = r.height - px(cs.borderTopWidth) - px(cs.paddingTop) - px(cs.borderBottomWidth) - px(cs.paddingBottom);
  const rel = (q) => ({ x: +(q.left - left).toFixed(3), y: +(q.top - top).toFixed(3), w: +q.width.toFixed(3), h: +q.height.toFixed(3) });
  const blocks = [];
  const BLOCK = `p,h1,h2,h3,h4,h5,h6,ul,ol,li,blockquote,hr,pre,div.highlight,table,details,dl,section,${T.ROW}`;
  for (const el of body.querySelectorAll(BLOCK)) {
    const tag = T.blockTag(el);
    if (tag) blocks.push({ tag, ...rel(el.getBoundingClientRect()) });
  }
  const seg = new Intl.Segmenter(undefined, { granularity: "grapheme" });
  const texts = [];
  const OWNERS = `p,h1,h2,h3,h4,h5,h6,li,pre,th,td,${T.TEXT}`;
  for (const el of body.querySelectorAll(OWNERS)) {
    const lines = [];
    let cur = null;
    let prev = null;
    const range = document.createRange();
    const walker = document.createTreeWalker(el, NodeFilter.SHOW_TEXT, {
      acceptNode: (n) => (n.parentElement.closest(OWNERS) === el ? NodeFilter.FILTER_ACCEPT : NodeFilter.FILTER_REJECT),
    });
    for (let node = walker.nextNode(); node; node = walker.nextNode()) {
      for (const { segment, index } of seg.segment(node.data)) {
        if (segment === "\n") {
          cur = null;
          prev = null;
          continue;
        }
        range.setStart(node, index);
        range.setEnd(node, index + segment.length);
        const q = [...range.getClientRects()].filter((x) => x.width > 0 || x.height > 0)[0];
        if (!q) continue;
        const space = /^\s+$/.test(segment);
        const middle = (q.top + q.bottom) / 2;
        if (cur && prev && middle > prev.top && middle < prev.bottom) cur.text += segment;
        else {
          cur = { text: segment, left: Infinity, right: -Infinity, top: q.top, bottom: q.bottom };
          lines.push(cur);
        }
        prev = q;
        cur.top = Math.min(cur.top, q.top);
        cur.bottom = Math.max(cur.bottom, q.bottom);
        if (!space) {
          cur.left = Math.min(cur.left, q.left);
          cur.right = Math.max(cur.right, q.right);
        }
      }
    }
    if (lines.length) texts.push({ tag: T.textTag(el), lines: lines.map((l) => ({ text: l.text, x: Number.isFinite(l.left) ? +(l.left - left).toFixed(3) : 0, w: Number.isFinite(l.left) ? +(l.right - l.left).toFixed(3) : 0 })) });
  }
  const maskRects = [];
  for (const sel of masks)
    for (const m of body.querySelectorAll(sel)) {
      const q = m.getBoundingClientRect();
      const style = getComputedStyle(m);
      if (q.width && q.height && style.visibility !== "hidden" && style.display !== "none" && style.opacity !== "0") maskRects.push({ sel, ...rel(q) });
    }
  const images = [...body.querySelectorAll("img")].filter((img) => img.getClientRects().length).map((img) => ({ src: img.currentSrc, natural: [img.naturalWidth, img.naturalHeight], complete: img.complete, ...rel(img.getBoundingClientRect()) }));
  return { box: { x: left + scrollX, y: top + scrollY, w: width, h: height }, blocks, texts, tasks: T.boxes(body, rel), images, maskRects, html: body.innerHTML };
}

function settled() {
  return [...document.querySelectorAll(".markdown-body img")].every((img) => img.complete);
}

function unready(f, images) {
  return images
    .filter((img) => f.media?.[key(img.src)])
    .filter((img) => !img.complete || (f.media[key(img.src)] === "broken") !== (img.natural[0] === 0))
    .map((img) => `${f.key}: ${key(img.src)} ${img.natural[0] === 0 ? "broken" : "loaded"}, fixture ${f.media[key(img.src)]}`);
}

function crop(png, box) {
  const x = Math.round(box.x * DPR);
  const y = Math.round(box.y * DPR);
  const w = Math.round((box.x + box.w) * DPR) - x;
  const h = Math.round((box.y + box.h) * DPR) - y;
  const out = new PNG({ width: w, height: h });
  PNG.bitblt(png, out, x, y, w, h, 0, 0);
  return PNG.sync.write(out);
}

const browser = await launch();
const stamp = { browser: browser.version(), clock: FIXED_CLOCK.toISOString(), launchArgs: LAUNCH_ARGS, blockedUrls: BLOCKED_URLS, harness: sha(readFileSync(new URL(import.meta.url))), pages: [], fixtures: [] };
const rules = {};

for (const [theme, width] of VARIANTS) {
  const variant = `${theme}-${width}`;
  mkdirSync(join(outDir, variant), { recursive: true });
  for (const page of pages) {
    const ids = page.fixtures.filter((f) => f.surface !== "description").map((f) => f.id);
    const parity = { kind: page.kind, bodyOf: bodyOf.toString(), list: page.fixtures.filter((f) => f.suite === "parity").map((f) => ({ id: f.id, surface: f.surface, html: f.bodyHtml })) };
    for (let attempt = 1; ; attempt++) {
      const { context, page: tab } = await newPage(browser, { width, height: 900, dpr: DPR, theme });
      const css = [];
      tab.on("response", async (r) => {
        try {
          if (r.request().resourceType() === "stylesheet" && r.ok()) css.push({ url: r.url(), sha256: sha(await r.body()) });
        } catch (e) {
          if (!tab.isClosed()) throw e;
        }
      });
      const resp = await visit(tab, page.url);
      await tab.evaluate(() => document.fonts.ready);
      await tab.evaluate(installTasks);
      await tab.mouse.move(0, 0);
      try {
        await tab.waitForFunction(hydration, { ids, ok: true }, { timeout: HYDRATION_TIMEOUT, polling: 100 });
      } catch {}
      const before = await tab.evaluate(hydration, { ids, ok: false });
      if (before.problems.length) throw new Error(`hydration incomplete after ${HYDRATION_TIMEOUT / 1000} s in ${variant} ${page.url}: ${before.problems.join("; ")}`);
      await tab.waitForTimeout(1000);
      const old = await tab.evaluate(stale, parity);
      if (old.length) {
        await context.close();
        if (attempt === ATTEMPTS) throw new Error(`page HTML differs from the fixture HTML after ${ATTEMPTS} loads in ${variant} ${page.url}: ${old.join(", ")}`);
        console.error(`${variant} ${page.url}: ${old.length} bodies differ from the fixture HTML, reload ${attempt}`);
        await new Promise((r) => setTimeout(r, RETRY_MS));
        continue;
      }
      const rule = await tab.evaluate(pageRule, ids);
      if (rule.forms || rule.missing.length) throw new Error(`capture rule fails on ${page.url} in ${variant}: ${rule.forms} forms, missing ${rule.missing.join(", ")}`);
      await tab.waitForFunction(settled, null, { timeout: HYDRATION_TIMEOUT, polling: 100 });
      await clipScrollers(tab);
      const shot = PNG.sync.read(await tab.screenshot({ fullPage: true, animations: "disabled", caret: "hide" }));
      const after = await tab.evaluate(hydration, { ids, ok: false });
      if (after.problems.length || JSON.stringify(after.labels) !== JSON.stringify(before.labels)) throw new Error(`time labels changed during the screenshot in ${variant} ${page.url}`);
      const geos = [];
      for (const f of page.fixtures) geos.push([f, await tab.evaluate(measure, { id: f.id, surface: f.surface, masks: MASKS, bodyOf: bodyOf.toString() })]);
      const pending = geos.flatMap(([f, geo]) => unready(f, geo.images));
      if (pending.length) {
        await context.close();
        if (attempt === ATTEMPTS) throw new Error(`images not as pinned after ${ATTEMPTS} loads in ${variant} ${page.url}: ${pending.join("; ")}`);
        console.error(`${variant} ${page.url}: ${pending[0]}, reload ${attempt}`);
        await new Promise((r) => setTimeout(r, RETRY_MS));
        continue;
      }
      const shifts = geos.map(([f, geo]) => moved(`tests/golden/page/markdown/${variant}`, f.key, "box", geo.box)).filter(Boolean);
      if (shifts.length) {
        await context.close();
        if (attempt === ATTEMPTS) throw new Error(`page moved against git after ${ATTEMPTS} loads in ${variant} ${page.url}: ${shifts.join("; ")}`);
        console.error(`${variant} ${page.url}: page moved, ${shifts[0]}, reload ${attempt}`);
        await new Promise((r) => setTimeout(r, RETRY_MS));
        continue;
      }
      stamp.pages.push({ variant, url: page.url, kind: page.kind, status: resp.status(), forms: rule.forms, fixtures: ids.length, stylesheets: css });
      for (const [f, geo] of geos) {
        const png = crop(shot, geo.box);
        const { html, images, ...measured } = geo;
        const geometry = { ...measured, ...(images.length ? { images: images.map(({ src, complete, ...img }) => ({ src: redact(src), ...img })) } : {}) };
        writeFileSync(join(outDir, variant, `${f.key}.png`), png);
        writeFileSync(join(outDir, variant, `${f.key}.json`), JSON.stringify({ key: f.key, variant, ...geometry }) + "\n");
        writeFileSync(join(outDir, variant, `${f.key}.html`), redact(html));
        const masked = geometry.maskRects.reduce((s, m) => s + m.w * m.h, 0);
        stamp.fixtures.push({ key: f.key, variant, page: page.url, suite: f.suite, crop: geometry.box, maskedShare: +(masked / (geometry.box.w * geometry.box.h)).toFixed(4), png: sha(png) });
      }
      if (rulesOut) {
        const found = await tab.evaluate(readRules, { rules: RULES, props: PROPS, ids: page.fixtures.filter((f) => f.suite === "parity" && f.surface !== "description").map((f) => f.id) });
        const into = ((rules[variant] ??= {})[page.kind] ??= {});
        for (const [k, v] of Object.entries(found)) into[k] ??= v;
      }
      await context.close();
      break;
    }
  }
}
await browser.close();
writeFileSync(join(outDir, "stamp.json"), JSON.stringify({ ...stamp, takenAt: new Date().toISOString() }, null, 1) + "\n");
if (rulesOut) writeFileSync(rulesOut, JSON.stringify({ browser: stamp.browser, clock: stamp.clock, rules }, null, 1) + "\n");
console.log(JSON.stringify({ pages: stamp.pages.length, fixtures: stamp.fixtures.length, browser: stamp.browser }));
