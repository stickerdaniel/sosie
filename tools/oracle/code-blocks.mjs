import { readFileSync, readdirSync, writeFileSync } from "node:fs";
import { clipScrollers, launch, newPage, steady, visit } from "./lib.mjs";

const FIXTURE = "tests/fixtures/github/code-blocks.json";
const PAIRS = "tests/fixtures/github/markdown";
const SETTLE_MS = 1500;
const STABLE_MS = 500;
const ATTEMPTS = 4;
const DPR = 2;
const CONTROL = '<p dir="auto">Control</p><ul dir="auto"><li><p dir="auto">Control</p></li></ul><details><summary>Control</summary></details>';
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
    } else if (pre.querySelector(":scope > code:only-child") && !parent?.matches("div.snippet-clipboard-content")) {
      const div = document.createElement("div");
      div.className = "snippet-clipboard-content notranslate position-relative overflow-auto";
      div.setAttribute("data-snippet-clipboard-copy-content", copy);
      pre.replaceWith(div);
      div.append(pre);
    }
  }
  return t;
}

async function withPosted(page, html, read) {
  const template = await page.evaluateHandle(posted, html);
  try {
    return await read(template);
  } finally {
    await template.dispose();
  }
}

function wrappers(template, bodyHtml) {
  const actual = document.createElement("template");
  actual.innerHTML = bodyHtml;
  return [template, actual].map((t) =>
    [...t.content.querySelectorAll("pre")].map((pre) => (pre.parentElement ?? pre).outerHTML)
  );
}

function fixtureHtml(template) {
  for (const pre of template.content.querySelectorAll("pre")) {
    if (pre.firstChild instanceof Text && pre.firstChild.data.startsWith("\n")) pre.prepend("\n");
  }
  return template.innerHTML;
}

function place({ id, surface, template }) {
  const root = surface === "description" ? document.getElementById(`issue-${id}`) ?? document.querySelector('[data-testid="issue-body"]') : document.getElementById(`issuecomment-${id}`);
  const box = surface === "description" ? root : root?.closest(".react-issue-comment, .timeline-comment, .js-timeline-item") ?? root;
  const body = box && [...box.querySelectorAll(".markdown-body")].find((e) => !e.querySelector(".markdown-body"));
  if (!body) return false;
  document.querySelectorAll("[data-code-blocks]").forEach((e) => e.removeAttribute("data-code-blocks"));
  body.setAttribute("data-code-blocks", "");
  if (template) body.replaceChildren(template.content.cloneNode(true));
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
  const rel = (el) => {
    const q = el.getBoundingClientRect();
    return { x: f(q.left - left), y: f(q.top - top), w: f(q.width), h: f(q.height) };
  };
  const blocks = [...body.querySelectorAll("p,h3,ul,li,blockquote,pre,div.highlight,table,details,summary")].map((el) => ({ tag: el.tagName.toLowerCase(), ...rel(el) }));
  const added = body.querySelectorAll(".zeroclipboard-container").length;
  const buttons = [...body.querySelectorAll("clipboard-copy")]
    .filter((el) => el.checkVisibility({ opacityProperty: true, visibilityProperty: true }))
    .map((el) => {
      const svg = el.querySelector("svg.octicon-copy");
      const [box, icon, css] = [rel(el), rel(svg), getComputedStyle(el)];
      const look = { icon: { ...icon, x: f(icon.x - box.x), y: f(icon.y - box.y) }, background: css.backgroundColor, border: css.borderTopColor, borderWidth: css.borderTopWidth, radius: css.borderTopLeftRadius, iconColor: getComputedStyle(svg).fill };
      return { box, look };
    });
  const snippets = body.querySelectorAll("div.highlight > pre, div.snippet-clipboard-content > pre").length;
  return { dpr: devicePixelRatio, bodyWidth: f(r.width - px(cs.paddingLeft) - px(cs.paddingRight)), height: f(r.height - px(cs.paddingTop) - px(cs.paddingBottom)), pageY: top + scrollY, added, snippets, blocks, buttons };
}

async function stable(page, target, template) {
  for (let attempt = 0; attempt < ATTEMPTS; attempt++) {
    if (await page.evaluate(place, { ...target, template })) {
      await clipScrollers(page);
      const first = await page.evaluate(measure);
      await page.waitForTimeout(STABLE_MS);
      const last = await page.evaluate(measure);
      if (first && JSON.stringify(first) === JSON.stringify(last)) return last;
    }
    if (attempt + 1 < ATTEMPTS) await page.waitForTimeout(SETTLE_MS);
  }
  return null;
}

async function markersMatch(page, target) {
  const read = await withPosted(page, CONTROL, (t) => stable(page, target, t));
  if (read?.dpr !== DPR || read.blocks.map((b) => b.tag).join(" ") !== "p ul li p details summary") return false;
  const [paragraph, , item, child, , summary] = read.blocks;
  return paragraph.h > 0 && item.y === child.y && item.h === child.h && child.h === paragraph.h && summary.h === paragraph.h;
}

async function captureBatch(browser, url, target, theme, width, cases, label) {
  for (let attempt = 1; attempt <= ATTEMPTS; attempt++) {
    const { context, page } = await newPage(browser, { width, height: 900, dpr: DPR, theme });
    try {
      await visit(page, url);
      await page.evaluate(() => document.fonts.ready);
      await page.waitForFunction(place, target, { timeout: 60000 });
      await page.waitForTimeout(SETTLE_MS);
      await page.mouse.move(0, 0);
      await steady(page);
      if (!(await markersMatch(page, target))) {
        console.error(`${label}: marker control failed before batch ${attempt}`);
        continue;
      }
      const batch = new Map();
      for (const c of cases) {
        const read = await withPosted(page, c.markdownHtml, (t) => stable(page, target, t));
        if (!read) throw new Error(`${label} ${c.key}: the page kept replacing the body`);
        const { dpr, added, snippets, buttons, ...geo } = read;
        if (dpr !== DPR) throw new Error(`${label} ${c.key}: expected DPR ${DPR}, got ${dpr}`);
        if (added !== snippets) throw new Error(`${label} ${c.key}: ${added} copy buttons for ${snippets} snippets`);
        for (const { look } of buttons) if (JSON.stringify((looks[theme] ??= look)) !== JSON.stringify(look)) throw new Error(`${label} ${c.key}: a copy button is ${JSON.stringify(look)}, another ${JSON.stringify(looks[theme])}`);
        batch.set(c, { ...geo, pageY: +(geo.pageY % 1).toFixed(3), buttons: buttons.map((b) => b.box) });
      }
      if (await markersMatch(page, target)) return batch;
      console.error(`${label}: marker control failed after batch ${attempt}`);
    } finally {
      await context.close();
    }
  }
  throw new Error(`${label}: marker controls failed in ${ATTEMPTS} fresh contexts`);
}

const fixture = JSON.parse(readFileSync(FIXTURE, "utf8"));
const pairs = readdirSync(PAIRS)
  .map((name) => JSON.parse(readFileSync(`${PAIRS}/${name}`, "utf8")))
  .filter((p) => p.markdownHtml?.includes("<pre"));
const looks = {};
const browser = await launch();
{
  const { context, page } = await newPage(browser, { width: 800, height: 900, dpr: DPR, theme: "light" });
  await page.setContent("<!doctype html><body></body>");
  let wrappersChecked = 0;
  for (const p of pairs) {
    const [ours, theirs] = await withPosted(page, p.markdownHtml, (t) => t.evaluate(wrappers, p.bodyHtml));
    if (JSON.stringify(ours) !== JSON.stringify(theirs)) throw new Error(`${p.key}: the posted form differs from the posted comment\n${ours.join("\n")}\n---\n${theirs.join("\n")}`);
    wrappersChecked += ours.length;
  }
  for (const c of fixture.cases) c.bodyHtml = await withPosted(page, c.markdownHtml, (t) => t.evaluate(fixtureHtml));
  console.error(`posted form matches ${wrappersChecked} code blocks in ${pairs.length} posted comments`);
  await context.close();
}
for (const c of fixture.cases) c.github = {};
for (const [surface, url, target] of SURFACES) {
  for (const [theme, width] of VARIANTS) {
    const variant = `${theme}-${width}`;
    const batch = await captureBatch(browser, url, target, theme, width, fixture.cases, `${surface} ${variant}`);
    for (const [c, geo] of batch) {
      c.github[surface] ??= {};
      c.github[surface][variant] = geo;
      console.error(`${surface} ${variant} ${c.key} ${geo.height}`);
    }
  }
}
fixture.button = looks;
fixture.browser = browser.version();
fixture.recorded = new Date().toISOString().slice(0, 10);
await browser.close();
writeFileSync(FIXTURE, `${JSON.stringify(fixture, null, 1)}\n`);
