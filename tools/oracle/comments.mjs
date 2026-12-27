import { createHash } from "node:crypto";
import { mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { createRequire } from "node:module";
import { BLOCKED_URLS, LAUNCH_ARGS, launch, clipScrollers, steady, visit } from "./lib.mjs";
import { moved } from "./moved.mjs";
import { installTasks } from "./tasks.mjs";

const { PNG } = createRequire("/oracle/package.json")("pngjs");
const [outDir] = process.argv.slice(2);
if (!outDir || outDir.startsWith("tests/golden")) {
  console.error("usage: comments.mjs <scratch-dir>");
  process.exit(2);
}

export const CLOCK = new Date("2026-12-02T00:00:00Z");
const TASK_CLOCK = new Date("2026-12-06T00:00:00Z");
const DPR = 2;
const VARIANTS = [
  ["light", 390],
  ["light", 800],
  ["dark", 390],
  ["dark", 800],
];
const PAGES = [
  ["https://github.com/stickerdaniel/sosie-canary/issues/3", CLOCK],
  ["https://github.com/stickerdaniel/sosie-canary/issues/4", CLOCK],
  ["https://github.com/stickerdaniel/sosie-canary/issues/5", CLOCK],
  ["https://github.com/stickerdaniel/sosie-canary/pull/10", CLOCK],
  ["https://github.com/stickerdaniel/sosie-canary/issues/16", TASK_CLOCK],
  ["https://github.com/stickerdaniel/sosie-canary/pull/17", TASK_CLOCK],
  ["https://github.com/stickerdaniel/sosie-canary/issues/19", TASK_CLOCK],
  ["https://github.com/stickerdaniel/sosie-canary/pull/20", TASK_CLOCK],
];
const URLS = PAGES.map(([url]) => url);
const HYDRATION_TIMEOUT = 60000;
const ATTEMPTS = 4;
const RETRY_MS = 20000;
const sha = (b) => createHash("sha256").update(b).digest("hex");

const fixtures = readdirSync("tests/fixtures/github/markdown")
  .filter((n) => n.endsWith(".json"))
  .map((n) => JSON.parse(readFileSync(`tests/fixtures/github/markdown/${n}`, "utf8")))
  .filter((f) => f.suite === "parity" && f.surface !== "description" && URLS.includes(f.page.url));
const pages = PAGES.map(([url, clock]) => ({ url, clock, kind: fixtures.find((f) => f.page.url === url).page.kind, fixtures: fixtures.filter((f) => f.page.url === url) }));

async function apiIds(url) {
  const [, owner, repo, , number] = new URL(url).pathname.split("/");
  const ids = [];
  for (let next = `https://api.github.com/repos/${owner}/${repo}/issues/${number}/comments?per_page=100`; next; ) {
    const token = process.env.GITHUB_TOKEN;
    const r = await fetch(next, { headers: { accept: "application/vnd.github+json", ...(token ? { authorization: `Bearer ${token}` } : {}) } });
    if (!r.ok) throw new Error(`${next}: HTTP ${r.status}`);
    ids.push(...(await r.json()).map((c) => String(c.id)));
    next = r.headers.get("link")?.match(/<([^>]+)>;\s*rel="next"/)?.[1];
  }
  return ids.sort();
}

function hydration({ ids, ok }) {
  const problems = [];
  const labels = {};
  for (const id of ids) {
    const anchor = document.getElementById(`issuecomment-${id}`);
    if (!anchor) {
      problems.push(`${id}: not on the page`);
      continue;
    }
    const root = anchor.closest('[data-testid^="timeline-row-border-"]') ?? anchor.closest(".timeline-comment") ?? anchor.querySelector(".timeline-comment") ?? anchor;
    labels[id] = [];
    for (const t of root.querySelectorAll("relative-time")) {
      const drawn = t.shadowRoot ? t.shadowRoot.textContent.trim() : "";
      const fallback = t.textContent.trim();
      labels[id].push(drawn);
      if (!drawn) problems.push(`${id}: relative-time without drawn text`);
      else if (drawn === fallback) problems.push(`${id}: relative-time still draws its fallback "${fallback}"`);
    }
    for (const img of root.querySelectorAll("img")) if (!img.complete || !img.naturalWidth) problems.push(`${id}: image ${img.src} not loaded`);
  }
  return ok ? problems.length === 0 : { problems, labels };
}

function pageRule(ids) {
  const forms = document.querySelectorAll("form.js-review-hidden-comment-ids").length;
  const onPage = [...document.querySelectorAll("[id^=issuecomment-]")].map((e) => e.id.slice(13)).filter((s) => /^\d+$/.test(s));
  return { forms, onPage: [...new Set(onPage)], missing: ids.filter((id) => !onPage.includes(String(id))) };
}

function stale({ kind, list }) {
  const T = window.sosieTasks;
  return list
    .filter(({ id, html }) => {
      const anchor = document.getElementById(`issuecomment-${id}`);
      const box = anchor.closest('[data-testid^="timeline-row-border-"]') ?? anchor.closest(".timeline-comment") ?? anchor.querySelector(".timeline-comment");
      const body = [...box.querySelectorAll(".markdown-body")].find((e) => !e.querySelector(".markdown-body"));
      const want = document.createElement("template");
      want.innerHTML = html;
      const unhydrated = kind === "issue" && body.querySelector(".contains-task-list") && !body.querySelector(".base-task-list-item");
      return unhydrated || T.shape(body) !== T.shape(want.content) || T.identity(body) !== T.identity(want.content);
    })
    .map(({ id }) => id);
}

function measure({ id, kind }) {
  const T = window.sosieTasks;
  const anchor = document.getElementById(`issuecomment-${id}`);
  const frame = anchor.closest('[data-testid^="timeline-row-border-"]') ?? anchor.closest(".timeline-comment") ?? anchor.querySelector(".timeline-comment");
  const f = frame.getBoundingClientRect();
  const fx = f.left;
  const fy = f.top;
  const r3 = (v) => +v.toFixed(3);
  const rel = (q) => ({ x: r3(q.left - fx), y: r3(q.top - fy), w: r3(q.width), h: r3(q.height) });
  const visible = (e) => {
    const s = getComputedStyle(e);
    const q = e.getBoundingClientRect();
    return q.width > 0 && q.height > 0 && s.visibility !== "hidden" && s.display !== "none" && s.opacity !== "0";
  };
  const body = [...frame.querySelectorAll(".markdown-body")].find((e) => !e.querySelector(".markdown-body"));
  const cs = getComputedStyle(body);
  const br = body.getBoundingClientRect();
  const px = (v) => parseFloat(v) || 0;
  const bodyBox = {
    left: br.left + px(cs.borderLeftWidth) + px(cs.paddingLeft),
    top: br.top + px(cs.borderTopWidth) + px(cs.paddingTop),
    width: br.width - px(cs.borderLeftWidth) - px(cs.paddingLeft) - px(cs.borderRightWidth) - px(cs.paddingRight),
    height: br.height - px(cs.borderTopWidth) - px(cs.paddingTop) - px(cs.borderBottomWidth) - px(cs.paddingBottom),
  };
  const inBody = (q) => ({ x: r3(q.left - bodyBox.left), y: r3(q.top - bodyBox.top), w: r3(q.width), h: r3(q.height) });
  const blocks = [];
  const BLOCK = `p,h1,h2,h3,h4,h5,h6,ul,ol,li,blockquote,hr,pre,div.highlight,table,details,dl,section,${T.ROW}`;
  for (const el of body.querySelectorAll(BLOCK)) {
    const tag = T.blockTag(el);
    if (tag) blocks.push({ tag, ...inBody(el.getBoundingClientRect()) });
  }
  const seg = new Intl.Segmenter(undefined, { granularity: "grapheme" });
  const texts = [];
  const OWNERS = `p,h1,h2,h3,h4,h5,h6,li,pre,${T.TEXT}`;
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
        if (!space) {
          cur.left = Math.min(cur.left, q.left);
          cur.right = Math.max(cur.right, q.right);
        }
      }
    }
    if (lines.length) texts.push({ tag: T.textTag(el), lines: lines.map((l) => ({ text: l.text, x: Number.isFinite(l.left) ? r3(l.left - bodyBox.left) : 0, w: Number.isFinite(l.left) ? r3(l.right - l.left) : 0 })) });
  }
  const parts = [];
  const textRect = (el) => {
    const range = document.createRange();
    range.selectNodeContents(el);
    return range.getBoundingClientRect();
  };
  const part = (role, el, text = "") => el && visible(el) && parts.push({ role, ...rel(role === "author" ? textRect(el) : el.getBoundingClientRect()), text });
  const masks = [];
  const mask = (sel, el) => el && visible(el) && masks.push({ sel, ...rel(el.getBoundingClientRect()) });
  let header;
  let label;
  if (kind === "issue") {
    header = frame.querySelector('[class*="ActivityHeaderContainer"]');
    part("avatar", frame.querySelector('img[class*="activityAvatar"]'));
    part("author", frame.querySelector('a[class*="AuthorName"]'), frame.querySelector('a[class*="AuthorName"]').textContent.trim());
    const t = frame.querySelector('[class*="HeaderMutedText"] relative-time');
    label = t.shadowRoot.textContent.trim();
    part("time", t, label);
    for (const b of frame.querySelectorAll('[class*="BadgesGroupContainer"] [class*="Label"]')) part("badge", b, b.textContent.trim());
    const control = frame.querySelector('button[class*="CommentActionsIconButton"]');
    part("control", control);
    mask("control", control);
  } else {
    header = frame.querySelector(".timeline-comment-header");
    const author = frame.querySelector(".timeline-comment-header a.author");
    part("author", author, author.textContent.trim());
    const t = frame.querySelector(".timeline-comment-header relative-time");
    label = t.shadowRoot.textContent.trim();
    part("time", t, label);
    for (const b of frame.querySelectorAll(".timeline-comment-header .Label")) part("badge", b, b.textContent.trim());
    const control = frame.querySelector(".timeline-comment-header summary.timeline-comment-action");
    part("control", control);
    mask("control", control);
  }
  for (const m of body.querySelectorAll("clipboard-copy")) mask("clipboard-copy", m);
  const img = frame.querySelector("img");
  return {
    frame: { x: r3(fx + scrollX), y: r3(fy + scrollY), w: r3(f.width), h: r3(f.height) },
    header: rel(header.getBoundingClientRect()),
    body: rel({ left: bodyBox.left, top: bodyBox.top, width: bodyBox.width, height: bodyBox.height }),
    blocks,
    texts,
    tasks: T.boxes(body, inBody),
    parts,
    masks,
    label,
    avatarUrl: img ? img.currentSrc || img.src : null,
    html: body.innerHTML,
  };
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

for (const page of pages) page.api = await apiIds(page.url);
const browser = await launch();
const stamp = { browser: browser.version(), clock: CLOCK.toISOString(), launchArgs: LAUNCH_ARGS, blockedUrls: BLOCKED_URLS, harness: sha(readFileSync(new URL(import.meta.url))), pages: [], fixtures: [], avatars: {} };
mkdirSync(join(outDir, "avatars"), { recursive: true });

async function capture(theme, width, page) {
  const variant = `${theme}-${width}`;
  const ids = page.fixtures.map((f) => f.id);
  const parity = page.fixtures.map((f) => ({ id: f.id, html: f.bodyHtml }));
  for (let attempt = 1; ; attempt++) {
    const context = await browser.newContext({ viewport: { width, height: 900 }, deviceScaleFactor: DPR, colorScheme: theme, locale: "en-US", timezoneId: "UTC" });
    await context.clock.setFixedTime(page.clock);
    const tab = await context.newPage();
    const css = [];
    const avatars = new Map();
    tab.on("response", async (r) => {
      const type = r.request().resourceType();
      try {
        if (type === "stylesheet" && r.ok()) css.push({ url: r.url(), sha256: sha(await r.body()) });
        if (type === "image" && r.url().startsWith("https://avatars.githubusercontent.com/") && r.ok()) avatars.set(r.url(), { body: await r.body(), type: r.headers()["content-type"] });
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
    const old = await tab.evaluate(stale, { kind: page.kind, list: parity });
    if (old.length) {
      await context.close();
      if (attempt === ATTEMPTS) throw new Error(`page HTML differs from the fixture HTML after ${ATTEMPTS} loads in ${variant} ${page.url}: ${old.join(", ")}`);
      console.error(`${variant} ${page.url}: ${old.length} bodies differ from the fixture HTML, reload ${attempt}`);
      await new Promise((r) => setTimeout(r, RETRY_MS));
      continue;
    }
    const rule = await tab.evaluate(pageRule, ids);
    if (rule.forms || rule.missing.length) throw new Error(`capture rule fails on ${page.url} in ${variant}: ${rule.forms} forms, missing ${rule.missing.join(", ")}`);
    const onPage = [...rule.onPage].sort();
    if (onPage.join() !== page.api.join()) throw new Error(`capture rule fails on ${page.url} in ${variant}: page ids ${onPage.join(", ")} differ from API ids ${page.api.join(", ")}`);
    await clipScrollers(tab);
    await steady(tab);
    const shot = PNG.sync.read(await tab.screenshot({ fullPage: true, animations: "disabled", caret: "hide" }));
    const after = await tab.evaluate(hydration, { ids, ok: false });
    if (after.problems.length || JSON.stringify(after.labels) !== JSON.stringify(before.labels)) throw new Error(`time labels changed during the screenshot in ${variant} ${page.url}`);
    const geos = [];
    for (const f of page.fixtures) geos.push([f, await tab.evaluate(measure, { id: f.id, kind: page.kind })]);
    const shifts = geos.map(([f, geo]) => moved(`tests/golden/page/comment/${variant}`, f.key, "frame", geo.frame)).filter(Boolean);
    if (shifts.length) {
      await context.close();
      if (attempt === ATTEMPTS) throw new Error(`page moved against git after ${ATTEMPTS} loads in ${variant} ${page.url}: ${shifts.join("; ")}`);
      console.error(`${variant} ${page.url}: page moved, ${shifts[0]}, reload ${attempt}`);
      await new Promise((r) => setTimeout(r, RETRY_MS));
      continue;
    }
    stamp.pages.push({ variant, url: page.url, kind: page.kind, clock: page.clock.toISOString(), status: resp.status(), forms: rule.forms, fixtures: ids.length, apiIds: page.api.length, stylesheets: css });
    for (const [f, geo] of geos) {
      const png = crop(shot, geo.frame);
      const { html, avatarUrl, ...geometry } = geo;
      let avatar = null;
      if (avatarUrl) {
        const a = avatars.get(avatarUrl);
        if (!a) throw new Error(`${variant} ${f.key}: avatar ${avatarUrl} was not recorded`);
        avatar = sha(a.body);
        const ext = a.type === "image/png" ? "png" : a.type === "image/jpeg" ? "jpg" : "bin";
        writeFileSync(join(outDir, "avatars", `${avatar}.${ext}`), a.body);
        stamp.avatars[avatar] = { url: avatarUrl, type: a.type, bytes: a.body.length };
      }
      writeFileSync(join(outDir, variant, `${f.key}.png`), png);
      writeFileSync(join(outDir, variant, `${f.key}.json`), JSON.stringify({ key: f.key, variant, viewport: width, kind: page.kind, clock: page.clock.toISOString(), avatar, ...geometry }) + "\n");
      writeFileSync(join(outDir, variant, `${f.key}.html`), html);
      const masked = geometry.masks.reduce((s, m) => s + m.w * m.h, 0);
      stamp.fixtures.push({ key: f.key, variant, page: page.url, crop: geometry.frame, label: geometry.label, maskedShare: +(masked / (geometry.frame.w * geometry.frame.h)).toFixed(4), avatar, png: sha(png) });
    }
    await context.close();
    return;
  }
}

for (const [theme, width] of VARIANTS) mkdirSync(join(outDir, `${theme}-${width}`), { recursive: true });
for (const page of pages) await Promise.all(VARIANTS.map(([theme, width]) => capture(theme, width, page)));
await browser.close();
stamp.pages.sort((a, b) => (a.url + a.variant).localeCompare(b.url + b.variant));
stamp.fixtures.sort((a, b) => (a.key + a.variant).localeCompare(b.key + b.variant));
writeFileSync(join(outDir, "stamp.json"), JSON.stringify({ ...stamp, takenAt: new Date().toISOString() }, null, 1) + "\n");
console.log(JSON.stringify({ pages: stamp.pages.length, fixtures: stamp.fixtures.length, avatars: Object.keys(stamp.avatars), browser: stamp.browser }));
