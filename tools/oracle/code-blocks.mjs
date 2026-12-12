import { readFileSync, readdirSync, writeFileSync } from "node:fs";
import { clipScrollers, launch, newPage, visit } from "./lib.mjs";

const FIXTURE = "tests/fixtures/github/code-blocks.json";
const PAIRS = "tests/fixtures/github/markdown";
const SETTLE_MS = 1500;
const STABLE_MS = 500;
const ATTEMPTS = 4;
const SURFACES = [
  ["issue", "https://github.com/stickerdaniel/sosie-canary/issues/16", { id: 7429798165, surface: "comment" }],
  ["pull", "https://github.com/stickerdaniel/sosie-canary/pull/17", { id: 7429804194, surface: "comment" }],
  ["description", "https://github.com/stickerdaniel/sosie-canary/pull/17", { id: 6805170584, surface: "description" }],
];
const VARIANTS = [["light", 390], ["light", 800], ["dark", 390], ["dark", 800]];

function posted(html) {
  const t = document.createElement("template");
  t.innerHTML = html;
  for (const pre of t.content.querySelectorAll("pre")) {
    const copy = pre.textContent.replace(/\n$/, "");
    const parent = pre.parentElement;
    if (parent?.matches("div.highlight")) {
      parent.classList.add("notranslate", "position-relative", "overflow-auto");
      parent.setAttribute("data-snippet-clipboard-copy-content", copy);
    } else {
      const div = document.createElement("div");
      div.className = "snippet-clipboard-content notranslate position-relative overflow-auto";
      div.setAttribute("data-snippet-clipboard-copy-content", copy);
      pre.replaceWith(div);
      div.append(pre);
    }
  }
  return { html: t.innerHTML, wrappers: [...t.content.querySelectorAll("pre")].map((pre) => pre.parentElement.outerHTML) };
}

function wrappers(html) {
  const t = document.createElement("template");
  t.innerHTML = html;
  return [...t.content.querySelectorAll("pre")].map((pre) => (pre.parentElement ?? pre).outerHTML);
}

function place({ id, surface, html }) {
  const root = surface === "description" ? document.getElementById(`issue-${id}`) ?? document.querySelector('[data-testid="issue-body"]') : document.getElementById(`issuecomment-${id}`);
  const box = surface === "description" ? root : root?.closest(".react-issue-comment, .timeline-comment, .js-timeline-item") ?? root;
  const body = box && [...box.querySelectorAll(".markdown-body")].find((e) => !e.querySelector(".markdown-body"));
  if (!body) return false;
  document.querySelectorAll("[data-code-blocks]").forEach((e) => e.removeAttribute("data-code-blocks"));
  body.setAttribute("data-code-blocks", "");
  if (html !== null) body.innerHTML = html;
  return true;
}

function measure() {
  const body = document.querySelector("[data-code-blocks]");
  if (!body) return null;
  const cs = getComputedStyle(body);
  const r = body.getBoundingClientRect();
  const px = (v) => parseFloat(v) || 0;
  const left = r.left + px(cs.borderLeftWidth) + px(cs.paddingLeft);
  const top = r.top + px(cs.borderTopWidth) + px(cs.paddingTop);
  const f = (v) => +v.toFixed(3);
  const blocks = [...body.querySelectorAll("p,h3,ul,li,blockquote,pre,div.highlight")].map((el) => {
    const q = el.getBoundingClientRect();
    return { tag: el.tagName.toLowerCase(), x: f(q.left - left), y: f(q.top - top), w: f(q.width), h: f(q.height) };
  });
  const buttons = body.querySelectorAll(".zeroclipboard-container").length;
  return { bodyWidth: f(r.width - px(cs.paddingLeft) - px(cs.paddingRight)), height: f(r.height - px(cs.paddingTop) - px(cs.paddingBottom)), pageY: top + scrollY, buttons, blocks };
}

async function resetMarkerMetrics(page, session) {
  for (const deviceScaleFactor of [1, 2]) {
    await session.send("Emulation.setDeviceMetricsOverride", { ...page.viewportSize(), deviceScaleFactor, mobile: false });
    const dpr = await page.evaluate(async () => {
      await document.fonts.ready;
      await new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)));
      return devicePixelRatio;
    });
    if (dpr !== deviceScaleFactor) throw new Error(`Expected DPR ${deviceScaleFactor}, got ${dpr}`);
  }
}

const fixture = JSON.parse(readFileSync(FIXTURE, "utf8"));
const pairs = readdirSync(PAIRS)
  .map((name) => JSON.parse(readFileSync(`${PAIRS}/${name}`, "utf8")))
  .filter((p) => p.markdownHtml?.includes("<pre"));
const browser = await launch();
{
  const { context, page } = await newPage(browser, { width: 800, height: 900, dpr: 2, theme: "light" });
  await page.setContent("<!doctype html><body></body>");
  let wrappersChecked = 0;
  for (const p of pairs) {
    const ours = (await page.evaluate(posted, p.markdownHtml)).wrappers;
    const theirs = await page.evaluate(wrappers, p.bodyHtml);
    if (JSON.stringify(ours) !== JSON.stringify(theirs)) throw new Error(`${p.key}: the posted form differs from the posted comment\n${ours.join("\n")}\n---\n${theirs.join("\n")}`);
    wrappersChecked += ours.length;
  }
  for (const c of fixture.cases) c.bodyHtml = (await page.evaluate(posted, c.markdownHtml)).html;
  console.error(`posted form matches ${wrappersChecked} code blocks in ${pairs.length} posted comments`);
  await context.close();
}
for (const c of fixture.cases) c.github = {};
for (const [surface, url, target] of SURFACES) {
  for (const [theme, width] of VARIANTS) {
    const variant = `${theme}-${width}`;
    const { context, page } = await newPage(browser, { width, height: 900, dpr: 2, theme });
    const session = await context.newCDPSession(page);
    await visit(page, url);
    await page.evaluate(() => document.fonts.ready);
    await page.waitForFunction(place, { ...target, html: null }, { timeout: 60000 });
    await page.waitForTimeout(SETTLE_MS);
    await page.mouse.move(0, 0);
    for (const c of fixture.cases) {
      let read = null;
      for (let attempt = 1; !read; attempt++) {
        if (attempt > ATTEMPTS) throw new Error(`${surface} ${variant} ${c.key}: the page kept replacing the body`);
        if (!(await page.evaluate(place, { ...target, html: c.bodyHtml }))) throw new Error(`${surface} ${variant}: no markdown-body`);
        await clipScrollers(page);
        await resetMarkerMetrics(page, session);
        const first = await page.evaluate(measure);
        await page.waitForTimeout(STABLE_MS);
        const last = await page.evaluate(measure);
        if (first && JSON.stringify(first) === JSON.stringify(last)) read = last;
        else await page.waitForTimeout(SETTLE_MS);
      }
      const pres = (c.bodyHtml.match(/<pre/g) ?? []).length;
      if (read.buttons !== pres) throw new Error(`${surface} ${variant} ${c.key}: ${read.buttons} copy buttons for ${pres} code blocks`);
      const { buttons, ...geo } = read;
      c.github[surface] ??= {};
      c.github[surface][variant] = { ...geo, pageY: +(geo.pageY % 1).toFixed(3) };
      console.error(`${surface} ${variant} ${c.key} ${geo.height}`);
    }
    await context.close();
  }
}
fixture.browser = browser.version();
fixture.recorded = new Date().toISOString().slice(0, 10);
await browser.close();
writeFileSync(FIXTURE, `${JSON.stringify(fixture, null, 1)}\n`);
