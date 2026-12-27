import { createHash } from "node:crypto";
import { mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { createRequire } from "node:module";
import { BLOCKED_URLS, LAUNCH_ARGS, launch, clipScrollers, steady, visit } from "./lib.mjs";
import { installTasks } from "./tasks.mjs";

const { PNG } = createRequire("/oracle/package.json")("pngjs");
const [outDir, set = ""] = process.argv.slice(2);
const CLOCKS = { "": "2026-12-02T12:00:00Z", tasks: "2026-12-06T12:00:00Z" };
if (!outDir || outDir.startsWith("tests/golden") || !(set in CLOCKS)) {
  console.error(`usage: reviews.mjs <scratch-dir> [${Object.keys(CLOCKS).filter(Boolean).join("|")}]`);
  process.exit(2);
}

export const CLOCK = new Date(CLOCKS[set]);
const DPR = 2;
const VARIANTS = [
  ["light", 390],
  ["light", 800],
  ["dark", 390],
  ["dark", 800],
];
const DIR = set ? `tests/fixtures/github/review-${set}` : "tests/fixtures/github/review";
const HYDRATION_TIMEOUT = 60000;
const ATTEMPTS = 4;
const RETRY_MS = 20000;
const MASKS = [".timeline-comment-actions"];
const sha = (b) => createHash("sha256").update(b).digest("hex");

const pull = JSON.parse(readFileSync(`${DIR}/pull.json`, "utf8"));
const fixtures = readdirSync(DIR)
  .filter((n) => n.endsWith(".json") && n !== "pull.json")
  .map((n) => JSON.parse(readFileSync(`${DIR}/${n}`, "utf8")))
  .filter((f) => f.comment);
const reviews = pull.reviews.filter((r) => fixtures.some((f) => f.review?.id === r.id && f.review.key.startsWith("rv-")));
const items = [
  ...fixtures.map((f) => ({ key: f.key, kind: "thread", id: f.comment.id, sel: `#discussion_r${f.comment.id}`, up: "review-thread-collapsible" })),
  ...reviews.map((r) => ({ key: `review-${r.id}`, kind: "review", id: r.id, sel: `#pullrequestreview-${r.id}`, up: ".js-timeline-item" })),
];
const URL_ = pull.url;

async function apiThreadIds() {
  const [, owner, repo, , number] = new URL(URL_).pathname.split("/");
  const ids = [];
  for (let next = `https://api.github.com/repos/${owner}/${repo}/pulls/${number}/comments?per_page=100`; next; ) {
    const token = process.env.GITHUB_TOKEN;
    const r = await fetch(next, { headers: { accept: "application/vnd.github+json", ...(token ? { authorization: `Bearer ${token}` } : {}) } });
    if (!r.ok) throw new Error(`${next}: HTTP ${r.status}`);
    ids.push(...(await r.json()).filter((c) => !c.in_reply_to_id).map((c) => ({ id: String(c.id), review: c.pull_request_review_id })));
    next = r.headers.get("link")?.match(/<([^>]+)>;\s*rel="next"/)?.[1];
  }
  return ids;
}

async function openResolved() {
  await customElements.whenDefined("review-thread-collapsible");
  for (const button of document.querySelectorAll('[data-resolved="true"] .review-thread-chevron[aria-expanded="false"]')) button.click();
}

function hydration({ items, ok }) {
  const problems = [];
  const pending = [];
  const labels = {};
  for (const it of items) {
    const anchor = document.querySelector(it.sel);
    if (!anchor) {
      const closed = document.querySelector(`[data-resolved="true"][data-hidden-comment-ids*="${it.id}"]`);
      problems.push(`${it.key}: ${closed ? "in a resolved thread that is still closed" : "not on the page"}`);
      continue;
    }
    const root = anchor.closest(it.up) ?? anchor;
    labels[it.key] = [];
    for (const t of root.querySelectorAll("relative-time")) {
      const drawn = t.shadowRoot ? t.shadowRoot.textContent.trim() : "";
      const fallback = t.textContent.trim();
      labels[it.key].push(drawn);
      if (!drawn) problems.push(`${it.key}: relative-time without drawn text`);
      else if (drawn === fallback) problems.push(`${it.key}: relative-time still draws its fallback "${fallback}"`);
    }
    for (const img of root.querySelectorAll("img")) if (!img.complete || !img.naturalWidth) problems.push(`${it.key}: image ${img.src} not loaded`);
    if (root.querySelector("deferred-diff-lines.awaiting-highlight")) pending.push(it.key);
  }
  return ok ? problems.length === 0 && pending.length === 0 : { problems, pending, labels };
}

function pageRule() {
  const forms = document.querySelectorAll("form.js-review-hidden-comment-ids").length;
  const onPage = [...document.querySelectorAll("[id^=discussion_r]")].map((e) => e.id.slice(12)).filter((s) => /^\d+$/.test(s));
  return { forms, onPage: [...new Set(onPage)].sort() };
}

function measure({ sel, up, masks }) {
  const frame = document.querySelector(sel).closest(up) ?? document.querySelector(sel);
  const f = frame.getBoundingClientRect();
  const r3 = (v) => +v.toFixed(3);
  const rel = (q) => ({ x: r3(q.left - f.left), y: r3(q.top - f.top), w: r3(q.width), h: r3(q.height) });
  const visible = (e) => {
    const s = getComputedStyle(e);
    const q = e.getBoundingClientRect();
    return q.width > 0 && q.height > 0 && s.visibility !== "hidden" && s.display !== "none";
  };
  const runs = (cell) => {
    const out = [];
    const walk = (n, classes) => {
      for (const c of n.childNodes) {
        if (c.nodeType === 3) {
          if (c.data) out.push({ text: c.data, classes: classes.filter((k) => k.startsWith("pl-") || k === "x") });
        } else if (c.nodeType === 1) walk(c, [...classes, ...c.classList]);
      }
    };
    walk(cell, []);
    return out;
  };
  const lines = (el) => {
    const range = document.createRange();
    range.selectNodeContents(el);
    const tops = new Set([...range.getClientRects()].filter((q) => q.width > 0).map((q) => Math.round(q.top)));
    return tops.size;
  };
  const seg = new Intl.Segmenter(undefined, { granularity: "grapheme" });
  const textLines = (el, accept, left) => {
    const lines = [];
    let cur = null;
    let prev = null;
    const range = document.createRange();
    const walker = document.createTreeWalker(el, NodeFilter.SHOW_TEXT, {
      acceptNode: (n) => (accept(n) ? NodeFilter.FILTER_ACCEPT : NodeFilter.FILTER_REJECT),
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
          cur = { text: segment, left: Infinity, right: -Infinity };
          lines.push(cur);
        }
        prev = q;
        if (!space) {
          cur.left = Math.min(cur.left, q.left);
          cur.right = Math.max(cur.right, q.right);
        }
      }
    }
    return lines.map((l) => ({ text: l.text, x: Number.isFinite(l.left) ? r3(l.left - left) : 0, w: Number.isFinite(l.left) ? r3(l.right - l.left) : 0 }));
  };
  const markdown = (body) => {
    const cs = getComputedStyle(body);
    const br = body.getBoundingClientRect();
    const px = (v) => parseFloat(v) || 0;
    const left = br.left + px(cs.borderLeftWidth) + px(cs.paddingLeft);
    const top = br.top + px(cs.borderTopWidth) + px(cs.paddingTop);
    const inBody = (q) => ({ x: r3(q.left - left), y: r3(q.top - top), w: r3(q.width), h: r3(q.height) });
    const BLOB = ".js-suggested-changes-blob";
    const blocks = [...body.querySelectorAll(`p,h1,h2,h3,h4,h5,h6,ul,ol,li,blockquote,hr,pre,div.highlight,table,details,dl,section,${BLOB}`)]
      .filter((e) => e.matches(BLOB) || !e.closest(BLOB))
      .map((e) => ({ tag: e.matches(BLOB) ? "suggestion" : e.tagName.toLowerCase(), ...inBody(e.getBoundingClientRect()) }));
    const TEXT = `p,h1,h2,h3,h4,h5,h6,li,pre,${BLOB} .blob-code-inner`;
    const texts = [];
    for (const el of body.querySelectorAll(TEXT)) {
      if (!el.matches(".blob-code-inner") && el.closest(BLOB)) continue;
      const lines = textLines(el, (n) => n.parentElement.closest(TEXT) === el, left);
      if (lines.length) texts.push({ tag: el.matches(".blob-code-inner") ? "td" : el.tagName.toLowerCase(), lines });
    }
    return { blocks, texts, tasks: window.sosieTasks.boxes(body, inBody) };
  };
  const threads = [...frame.matches("review-thread-collapsible") ? [frame] : frame.querySelectorAll("review-thread-collapsible")].map((t) => {
    const header = t.querySelector(":scope > div");
    const label = t.querySelector(".js-multi-line-preview-start")?.closest("div.f6");
    const rows = [...t.querySelectorAll("table.diff-table tr")].map((tr) => {
      const code = tr.querySelector("td.blob-code");
      const nums = [...tr.querySelectorAll("td.blob-num")].map((n) => n.getAttribute("data-line-number"));
      const kind = code.classList.contains("blob-code-addition") ? "addition" : code.classList.contains("blob-code-deletion") ? "deletion" : code.classList.contains("blob-code-hunk") ? "hunk" : "context";
      const inner = tr.querySelector(".blob-code-inner") ?? code;
      return { kind, numbers: nums, ...rel(tr.getBoundingClientRect()), runs: runs(inner), textLines: textLines(inner, () => true, inner.getBoundingClientRect().left) };
    });
    const groups = [...t.querySelectorAll(".timeline-comment-group")].map((g) => {
      const h3 = g.querySelector("h3");
      const body = g.querySelector(".comment-body");
      const suggestions = [...body.querySelectorAll(".js-suggested-changes-blob")].map((b) => ({
        ...rel(b.getBoundingClientRect()),
        rows: [...b.querySelectorAll("tr")].map((tr) => {
          const cell = tr.querySelector(".blob-code-inner");
          return { kind: tr.querySelector(".blob-num-deletion") ? "deletion" : "addition", number: tr.querySelector("td")?.getAttribute("data-line-number"), ...rel(tr.getBoundingClientRect()), lines: cell ? lines(cell) : 0, runs: cell ? runs(cell) : [] };
        }),
      }));
      const blocks = [...body.querySelectorAll("p,ul,ol,li,pre,blockquote,table,h1,h2,h3,h4,h5,h6")].filter((e) => !e.closest(".js-suggested-changes-blob")).map((e) => ({ tag: e.tagName.toLowerCase(), ...rel(e.getBoundingClientRect()), lines: lines(e) }));
      const parts = [];
      const part = (role, el, text = "") => el && visible(el) && parts.push({ role, ...rel(el.getBoundingClientRect()), text });
      part("avatar", g.querySelector("img.avatar"));
      const author = g.querySelector("a.author");
      part("author", author, author?.textContent.trim());
      const time = g.querySelector("relative-time");
      part("time", time, time?.shadowRoot?.textContent.trim());
      for (const b of g.querySelectorAll(".Label")) part("badge", b, b.textContent.trim());
      return { h3: rel(h3.getBoundingClientRect()), body: rel(body.getBoundingClientRect()), blocks, suggestions, parts, markdown: markdown(body) };
    });
    return { ...rel(t.getBoundingClientRect()), header: rel(header.getBoundingClientRect()), label: label ? { ...rel(label.getBoundingClientRect()), text: label.textContent.replace(/\s+/g, " ").trim() } : null, rows, comments: groups };
  });
  const summary = frame.matches("review-thread-collapsible") ? null : (() => {
    const body = frame.querySelector(".TimelineItem-body");
    const box = frame.querySelector(".timeline-comment-group:not(review-thread-collapsible .timeline-comment-group)");
    const md = box?.querySelector(".comment-body");
    return {
      body: body ? { ...rel(body.getBoundingClientRect()), text: body.textContent.replace(/\s+/g, " ").trim() } : null,
      markdown: md ? markdown(md) : null,
      box: box ? rel(box.getBoundingClientRect()) : null,
      badge: rel(frame.querySelector(".TimelineItem-badge").getBoundingClientRect()),
    };
  })();
  const maskRects = [];
  for (const s of masks) for (const m of frame.querySelectorAll(s)) if (visible(m)) maskRects.push({ sel: s, ...rel(m.getBoundingClientRect()) });
  return { frame: { x: r3(f.left + scrollX), y: r3(f.top + scrollY), w: r3(f.width), h: r3(f.height) }, threads, summary, masks: maskRects };
}

function crop(png, box) {
  const x = Math.round(box.x * DPR);
  const y = Math.round(box.y * DPR);
  const w = Math.min(Math.round((box.x + box.w) * DPR) - x, png.width - x);
  const h = Math.min(Math.round((box.y + box.h) * DPR) - y, png.height - y);
  const out = new PNG({ width: w, height: h });
  PNG.bitblt(png, out, x, y, w, h, 0, 0);
  return PNG.sync.write(out);
}

const threads = await apiThreadIds();
const api = threads.map((t) => t.id).sort();
const listed = threads.filter((t) => pull.reviews.some((r) => r.id === t.review)).map((t) => t.id).sort();
const want = fixtures.map((f) => String(f.comment.id)).sort();
const browser = await launch();
const stamp = { browser: browser.version(), clock: CLOCK.toISOString(), launchArgs: LAUNCH_ARGS, blockedUrls: BLOCKED_URLS, harness: sha(readFileSync(new URL(import.meta.url))), set, url: URL_, pages: [], fixtures: [], avatars: {} };
mkdirSync(join(outDir, "avatars"), { recursive: true });

async function capture(theme, width) {
  const variant = `${theme}-${width}`;
  const slim = items.map(({ key, id, sel, up }) => ({ key, id, sel, up }));
  for (let attempt = 1; ; attempt++) {
    const context = await browser.newContext({ viewport: { width, height: 900 }, deviceScaleFactor: DPR, colorScheme: theme, locale: "en-US", timezoneId: "UTC" });
    await context.clock.setFixedTime(CLOCK);
    const tab = await context.newPage();
    const css = [];
    const avatars = new Map();
    tab.on("response", async (r) => {
      const type = r.request().resourceType();
      if (type === "stylesheet" && r.ok()) css.push({ url: r.url(), sha256: sha(await r.body()) });
      if (type === "image" && r.url().startsWith("https://avatars.githubusercontent.com/") && r.ok()) avatars.set(r.url(), { body: await r.body(), type: r.headers()["content-type"] });
    });
    const resp = await visit(tab, URL_);
    await tab.evaluate(() => document.fonts.ready);
    await tab.evaluate(installTasks);
    await tab.evaluate(openResolved);
    await tab.mouse.move(0, 0);
    try {
      await tab.waitForFunction(hydration, { items: slim, ok: true }, { timeout: HYDRATION_TIMEOUT, polling: 100 });
    } catch {}
    const before = await tab.evaluate(hydration, { items: slim, ok: false });
    if (before.problems.length || before.pending.length) {
      await context.close();
      if (attempt === ATTEMPTS) throw new Error(`hydration incomplete in ${variant}: ${[...before.problems, ...before.pending.map((k) => `${k}: awaiting highlight`)].join("; ")}`);
      await new Promise((r) => setTimeout(r, RETRY_MS));
      continue;
    }
    await tab.waitForTimeout(1000);
    const rule = await tab.evaluate(pageRule);
    if (rule.forms) throw new Error(`capture rule fails in ${variant}: ${rule.forms} hidden-conversation forms`);
    if (rule.onPage.join() !== api.join()) throw new Error(`capture rule fails in ${variant}: page threads ${rule.onPage.length} differ from API threads ${api.length}`);
    if (listed.join() !== want.join()) throw new Error(`fixture ids differ from API ids: ${want.length} against ${listed.length}`);
    await clipScrollers(tab);
    await steady(tab);
    const shot = PNG.sync.read(await tab.screenshot({ fullPage: true, animations: "disabled", caret: "hide" }));
    const after = await tab.evaluate(hydration, { items: slim, ok: false });
    if (JSON.stringify(after.labels) !== JSON.stringify(before.labels)) throw new Error(`time labels changed during the screenshot in ${variant}`);
    if (after.pending.length) throw new Error(`highlighting still pending after the screenshot in ${variant}: ${after.pending.join(", ")}`);
    stamp.pages.push({ variant, status: resp.status(), forms: rule.forms, threads: rule.onPage.length, awaitingHighlight: after.pending, stylesheets: css });
    for (const it of items) {
      const geo = await tab.evaluate(measure, { sel: it.sel, up: it.up, masks: MASKS });
      const png = crop(shot, geo.frame);
      writeFileSync(join(outDir, variant, `${it.key}.png`), png);
      writeFileSync(join(outDir, variant, `${it.key}.json`), JSON.stringify({ key: it.key, kind: it.kind, variant, viewport: width, labels: after.labels[it.key], ...geo }) + "\n");
      const masked = geo.masks.reduce((s, m) => s + m.w * m.h, 0);
      stamp.fixtures.push({ key: it.key, kind: it.kind, variant, crop: geo.frame, labels: after.labels[it.key], maskedShare: +(masked / (geo.frame.w * geo.frame.h)).toFixed(4), png: sha(png) });
    }
    for (const [url, a] of avatars) {
      const hash = sha(a.body);
      const ext = a.type === "image/png" ? "png" : a.type === "image/jpeg" ? "jpg" : "bin";
      writeFileSync(join(outDir, "avatars", `${hash}.${ext}`), a.body);
      stamp.avatars[hash] = { url, type: a.type, bytes: a.body.length };
    }
    await context.close();
    return;
  }
}

for (const [theme, width] of VARIANTS) mkdirSync(join(outDir, `${theme}-${width}`), { recursive: true });
for (const [theme, width] of VARIANTS) await capture(theme, width);
await browser.close();
stamp.pages.sort((a, b) => a.variant.localeCompare(b.variant));
stamp.fixtures.sort((a, b) => (a.key + a.variant).localeCompare(b.key + b.variant));
writeFileSync(join(outDir, "stamp.json"), JSON.stringify({ ...stamp, takenAt: new Date().toISOString() }, null, 1) + "\n");
console.log(JSON.stringify({ pages: stamp.pages.length, fixtures: stamp.fixtures.length, browser: stamp.browser }));
