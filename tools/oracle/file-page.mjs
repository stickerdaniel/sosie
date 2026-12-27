import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { launch, newPage, steady, visit } from "./lib.mjs";

const [out] = process.argv.slice(2);
const PAGE = "https://github.com/stickerdaniel/sosie/blob/main/README.md";
const FIXTURES = "tests/fixtures/github";
const WIDTHS = [390, 800];
const SETTLE_MS = 1500;
const STABLE_MS = 100;
const ATTEMPTS = 4;
const BROKEN = "f16-image-broken";
const MATH = ["f07-math-inline", "f08-math-block"];
const SNIPPET = '<div class="snippet-clipboard-content notranslate position-relative overflow-auto" data-snippet-clipboard-copy-content="code"><pre class="notranslate"><code class="notranslate">code\n</code></pre></div>';
const HIGHLIGHT = '<div class="highlight highlight-source-shell notranslate position-relative overflow-auto" dir="auto" data-snippet-clipboard-copy-content="code"><pre>code</pre></div>';
const CODE = { short: "npm install\nnpm run build\nnpm test", long: `short\n${"wider than the page, ".repeat(4)}end\nlast` };
const ALIGNED = {
  "div": (align, code) => `<div align="${align}" dir="auto">\n${code}\n</div>`,
  "cell": (align, code) => `<table><tbody><tr><td align="${align}">${code}</td><td>${"Words beside the code. ".repeat(4)}</td></tr></tbody></table>`,
};
const CONTAINERS = {
  "quote-last": (code) => `<blockquote>\n<p dir="auto">Quoted:</p>\n${code}\n</blockquote>`,
  "quote-in-quote": (code) => `<blockquote>\n<blockquote>\n${code}\n</blockquote>\n<p dir="auto">After.</p>\n</blockquote>`,
  "alert": (code) => `<div class="markdown-alert markdown-alert-note" dir="auto"><p class="markdown-alert-title" dir="auto">Note</p>${code}\n</div>\n<p dir="auto">After.</p>`,
  "list-last": (code) => `<ul dir="auto">\n<li>\n<p dir="auto">Item:</p>\n${code}\n</li>\n</ul>`,
  "list-first": (code) => `<ol dir="auto">\n<li>${code}</li>\n<li>Next</li>\n</ol>`,
  "details-last": (code) => `<details open=""><summary>More</summary>\n${code}\n</details>`,
  "details": (code) => `<details open=""><summary>More</summary>\n${code}\n</details>\n<p dir="auto">After.</p>`,
  "cell-last": (code) => `<table><tbody><tr><td>${code}</td><td>Beside</td></tr></tbody></table>`,
  "cell-first": (code) => `<table><tbody><tr><td>${code}<p dir="auto">After.</p></td></tr></tbody></table>`,
};

function place(html) {
  const body = document.querySelector("article.markdown-body");
  if (!body) return false;
  if (html !== null) body.innerHTML = html;
  return true;
}

function ready() {
  const snippets = [...document.querySelectorAll("article :is(.highlight, .snippet-clipboard-content)")];
  const players = [...document.querySelectorAll("article :is(animated-image, [data-animated-image])")];
  return snippets.every((el) => el.querySelector("clipboard-copy svg")) && players.every((el) => el.hasAttribute("data-catalyst"));
}

function measure() {
  const body = document.querySelector("article.markdown-body");
  const cs = getComputedStyle(body);
  const r = body.getBoundingClientRect();
  const px = (v) => parseFloat(v) || 0;
  const left = r.left + px(cs.borderLeftWidth) + px(cs.paddingLeft);
  const top = r.top + px(cs.borderTopWidth) + px(cs.paddingTop);
  const f = (v) => +v.toFixed(3);
  const rel = (el) => {
    const b = el.getBoundingClientRect();
    return [f(b.left - left), f(b.top - top), f(b.width), f(b.height)];
  };
  const blocks = [...body.querySelectorAll("p,h1,h2:not(.sr-only),h3,h4,h5,h6,ul,ol,li,dl,dt,dd,blockquote,hr,pre,div.highlight,div[align],table,details,summary,section")].map((el) => [el.tagName.toLowerCase(), ...rel(el.closest("pre") && el.closest(".highlight, .snippet-clipboard-content") || el)]);
  const buttons = [...body.querySelectorAll("clipboard-copy")].filter((el) => el.checkVisibility({ opacityProperty: true, visibilityProperty: true })).map(rel);
  const lines = [...body.querySelectorAll("[align] pre")].flatMap((pre) => {
    const range = document.createRange();
    range.selectNodeContents(document.createTreeWalker(pre, NodeFilter.SHOW_TEXT).nextNode());
    return [...range.getClientRects()].filter((r) => r.width > 0).map((r) => [f(r.left - left), f(r.width)]);
  });
  return { font: cs.fontSize, line: cs.lineHeight, width: f(r.width - px(cs.paddingLeft) - px(cs.paddingRight)), height: f(r.height - px(cs.paddingTop) - px(cs.paddingBottom)), blocks, buttons, ...(lines.length > 0 && { lines }) };
}

async function unloaded() {
  const images = [...document.querySelectorAll("article img")];
  await Promise.all(images.map((i) => i.decode().catch(() => undefined)));
  return images.filter((i) => i.naturalWidth === 0).map((i) => i.src);
}

async function loaded(page, key, html) {
  for (let attempt = 0; attempt < ATTEMPTS; attempt++) {
    await page.evaluate(place, html);
    const missing = await page.evaluate(unloaded);
    if (missing.length === 0 || key === BROKEN) return;
    await page.waitForTimeout(SETTLE_MS);
  }
  throw new Error(`${key}: an image did not load`);
}

const read = (path) => JSON.parse(readFileSync(path, "utf8"));
const emoji = read(`${FIXTURES}/markdown/i10-emoji-image.json`).bodyHtml;
const list = '<ul dir="auto">\n<li>One</li>\n<li>Two\n<ol dir="auto">\n<li>Three</li>\n</ol>\n</li>\n</ul>';
const own = Object.fromEntries([["list in a cell", `<table><tbody><tr><td>${list}</td><td>Beside</td></tr></tbody></table>`], ["emoji in a heading", emoji.replace("<p ", "<h1 ").replace("</p>", "</h1>")], ...Object.entries(CONTAINERS).flatMap(([key, put]) => [[`${key} snippet`, put(SNIPPET)], [`${key} highlight`, put(HIGHLIGHT)]]), ...Object.entries(ALIGNED).flatMap(([place, put]) => Object.entries(CODE).flatMap(([key, code]) => [[`${key} code in a centered ${place}`, put("center", SNIPPET.replace("code\n", () => `${code}\n`))], [`${key} code in a right ${place}`, put("right", HIGHLIGHT.replace(">code<", () => `>${code}<`))]]))]);
const cases = [
  ...readdirSync(`${FIXTURES}/markdown`).filter((n) => n.endsWith(".json")).sort().map((n) => n.slice(0, -".json".length)).filter((n) => !MATH.includes(n)).map((n) => [n, read(`${FIXTURES}/markdown/${n}.json`).bodyHtml]),
  ...["file-headings", "code-blocks", "definition-lists"].flatMap((name) => read(`${FIXTURES}/${name}.json`).cases.map((c) => [`${name}/${c.key}`, c.bodyHtml ?? c.html])),
  ...Object.entries(own),
];
const browser = await launch();
const pages = {};
for (const width of WIDTHS) {
  const { context, page } = await newPage(browser, { width, height: 900 });
  await visit(page, PAGE);
  await page.evaluate(() => document.fonts.ready);
  await page.waitForFunction(place, null, { timeout: 60000 });
  await page.waitForTimeout(SETTLE_MS);
  await page.mouse.move(0, 0);
  await steady(page);
  for (const [key, html] of cases) {
    await loaded(page, key, html);
    await page.waitForFunction(ready);
    const first = await page.evaluate(measure);
    await page.waitForTimeout(STABLE_MS);
    const last = await page.evaluate(measure);
    if (JSON.stringify(first) !== JSON.stringify(last)) throw new Error(`${key} at ${width} px moves`);
    (pages[key] ??= {})[width] = last;
  }
  console.error(`${width} px: ${cases.length} cases`);
  await context.close();
}
const record = { source: `Chromium in the reference image, logged out, at dpr 2: tools/oracle/capture-file-page.sh puts the body of each fixture into the article of ${PAGE} and measures each block relative to it, as tag, x, y, width and height. A pre has the box of its wrapper.`, browser: browser.version(), recorded: new Date().toISOString().slice(0, 10), cases: own, pages };
await browser.close();
writeFileSync(out, `${JSON.stringify(record).replace(/("\d+":\{"font)/g, "\n  $1").replace(/("[\w/ -]+":\{\n)/g, "\n $1")}\n`);
