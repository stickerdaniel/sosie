import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { crc32, deflateSync } from "node:zlib";
import { basename, join } from "node:path";
import { expect, test, type Page } from "@playwright/test";
import { resolved as galleryComment } from "../../../../tools/gallery.mjs";
import { images as slotImages, LOCK, slots } from "../../../../tools/slots.mjs";
import { ROOT, SOSIE } from "./paths.ts";
import type { FormatName, Job, Outcome, ThemeName, Warning } from "./protocol.ts";

const THEMES: readonly ThemeName[] = ["light", "dark"];
const FORMATS: readonly FormatName[] = ["png", "webp"];
const WIDTHS = [390, 800] as const;
const CANARIES = "tests/fixtures/github/review/resolved";
const REVIEWS = ["review-6147756268", "review-6147757898", "review-6147764557", "review-6147768842"].map(
  (id) => `${CANARIES}/${id}.json`,
);

const read = (path: string): string => readFileSync(join(ROOT, path), "utf8");
const sha256 = (bytes: Buffer): string => createHash("sha256").update(bytes).digest("hex");
const expected: Record<string, string> = JSON.parse(read("examples/expected.json"));

interface Example {
  prefix: string;
  kind: Job["kind"];
  input: string;
  width: number;
}

const EXAMPLES: readonly Example[] = [
  { prefix: "chart", kind: "chart", input: "examples/chart/metrics.json", width: 978 },
  { prefix: "comment", kind: "render", input: "examples/comment/resolved.json", width: 800 },
  { prefix: "review", kind: "render", input: "examples/review/resolved.json", width: 800 },
];

interface GalleryEntry {
  id: string;
  kind: string;
  fixture: string;
  width: number;
}

const gallery: GalleryEntry[] = JSON.parse(read("docs/gallery/manifest.json")).entries;
const comments = Map.groupBy(
  gallery.filter((e) => e.kind === "comment"),
  (e) => e.fixture,
);

function job(kind: Job["kind"], input: string, theme: ThemeName, format: FormatName, width: number, packs: "load" | "skip" = "load"): Job {
  return kind === "chart" ? { kind, input, theme, format, width } : { kind, input, theme, format, width, packs };
}

async function open(page: Page): Promise<string[]> {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
  await page.goto("/");
  await page.waitForFunction(() => window.harness !== undefined);
  return errors;
}

async function run(page: Page, job: Job): Promise<Outcome> {
  const outcome = await page.evaluate((job) => window.harness!.run(job), job);
  if (outcome.ok) test.info().annotations.push({ type: "render-ms", description: outcome.ms.toFixed(1) });
  return outcome;
}

function native(input: string, width: number): Record<ThemeName, string> {
  const prefix = test.info().outputPath(`native-${basename(input, ".json")}-${width}`);
  execFileSync(SOSIE, ["render", input, prefix, "--width", String(width), "--format", "png", "--allow-fallback"], {
    stdio: ["ignore", "ignore", "inherit"],
  });
  return { light: sha256(readFileSync(`${prefix}-light.png`)), dark: sha256(readFileSync(`${prefix}-dark.png`)) };
}

async function matchesNative(page: Page, file: string): Promise<void> {
  const input = readFileSync(file, "utf8");
  for (const width of WIDTHS) {
    const want = native(file, width);
    for (const theme of THEMES) {
      const outcome = await run(page, job("render", input, theme, "png", width));
      expect.soft(outcome, `${theme} at ${width} px`).toMatchObject({ ok: true, sha256: want[theme] });
    }
  }
}

test("the examples cover every hash of examples/expected.json", () => {
  const names = EXAMPLES.flatMap((e) => THEMES.flatMap((t) => FORMATS.map((f) => `${e.prefix}-${t}.${f}`)));
  expect(names.sort()).toEqual(Object.keys(expected).sort());
});

for (const example of EXAMPLES) {
  test(`${example.input} matches examples/expected.json`, async ({ page }) => {
    const errors = await open(page);
    const input = read(example.input);
    for (const theme of THEMES) {
      for (const format of FORMATS) {
        const name = `${example.prefix}-${theme}.${format}`;
        const outcome = await run(page, job(example.kind, input, theme, format, example.width));
        expect.soft(outcome, name).toMatchObject({ ok: true, sha256: expected[name] });
      }
    }
    expect(errors).toEqual([]);
  });
}

for (const [fixture, entries] of comments) {
  test(`gallery comment ${fixture} matches the native binary`, async ({ page }) => {
    const errors = await open(page);
    const [input, ...others] = entries.map((entry) => JSON.stringify(galleryComment(ROOT, entry)));
    for (const other of others) expect(other, `every gallery entry of ${fixture} has one input`).toBe(input);
    const file = test.info().outputPath(`${fixture}.json`);
    writeFileSync(file, input!);
    await matchesNative(page, file);
    expect(errors).toEqual([]);
  });
}

test(`the site slots render to ${LOCK}`, async ({ page }) => {
  const errors = await open(page);
  const lock: Record<string, string> = JSON.parse(read(LOCK));
  const images = slotImages(slots(ROOT));
  expect(images.map((image) => image.file).sort()).toEqual(Object.keys(lock).sort());
  for (const { slot, width, theme, format, file } of images) {
    const outcome = await run(page, job(slot.export, slot.input, theme, format, width));
    expect.soft(outcome, file).toMatchObject({ ok: true, sha256: lock[file] });
  }
  expect(errors).toEqual([]);
});

test("the canary reviews with ten threads are the pinned four", () => {
  const found = readdirSync(join(ROOT, CANARIES))
    .filter((f) => f.endsWith(".json"))
    .map((f) => `${CANARIES}/${f}`)
    .filter((path) => {
      const surface = JSON.parse(read(path));
      return surface.kind === "review" && surface.threads.length >= 10;
    });
  expect(found.sort()).toEqual([...REVIEWS].sort());
});

for (const review of REVIEWS) {
  test(`${review} renders inside the site limits and matches the native binary`, async ({ page }) => {
    const errors = await open(page);
    await matchesNative(page, join(ROOT, review));
    expect(errors).toEqual([]);
  });
}

test("each input renders with only its own packs, in any order", async ({ page }) => {
  const errors = await open(page);
  const base = galleryComment(ROOT, comments.get("m02-prose-wrap")![0]!);
  const variant = (name: string, html: string) => {
    const surface = structuredClone(base);
    surface.body.html += html;
    const file = test.info().outputPath(`${name}.json`);
    writeFileSync(file, JSON.stringify(surface));
    return { name, input: JSON.stringify(surface), want: native(file, 800) };
  };
  const arrows = variant("arrows", "<p>Swap ⇄ sides</p>");
  const hebrew = variant("hebrew", "<p>שלום ⇄</p>");
  const cjk = variant("cjk", "<p>漢字 ⇄</p>");
  const example = {
    name: "example",
    input: read("examples/comment/resolved.json"),
    want: { light: expected["comment-light.png"], dark: expected["comment-dark.png"] },
  };
  for (const theme of THEMES) {
    for (const step of [arrows, example, arrows, hebrew, cjk, hebrew, arrows]) {
      const outcome = await run(page, job("render", step.input, theme, "png", 800));
      expect.soft(outcome, `${step.name} ${theme}`).toMatchObject({ ok: true, sha256: step.want[theme] });
    }
  }
  expect(errors).toEqual([]);
});

test("a render without its pack returns a typed error and the next render matches", async ({ page }) => {
  const errors = await open(page);
  const input = read("examples/comment/resolved.json");
  const skip: Job = { kind: "render", input, theme: "light", format: "png", width: 800, packs: "skip" };
  expect(await run(page, skip)).toMatchObject({ ok: false, code: "pack-missing", trapped: false });
  expect(await run(page, { ...skip, input: "{" })).toMatchObject({ ok: false, code: "json-syntax", trapped: false });
  expect(await run(page, { ...skip, packs: "load" })).toMatchObject({ ok: true, sha256: expected["comment-light.png"] });
  expect(errors).toEqual([]);
});

const markdown = (html: string): string =>
  JSON.stringify({ kind: "markdown", body: { html, origin: "markdown-endpoint" } });
const fixtureHtml = (key: string): string => JSON.parse(read(`tests/fixtures/github/markdown/${key}.json`)).bodyHtml;
const pinned = (file: string): string => readFileSync(join(ROOT, "tests/fixtures/github/media", file)).toString("base64");

function withMedia(key: string, bytes: (file: string) => string = pinned): string {
  const fixture = JSON.parse(read(`tests/fixtures/github/markdown/${key}.json`));
  const media = Object.fromEntries(
    Object.entries(fixture.media as Record<string, string>).map(([url, file]) => [
      url,
      file === "broken" ? { state: "broken" } : { state: "loaded", bytes: bytes(file) },
    ]),
  );
  return JSON.stringify({ kind: "markdown", body: { html: fixture.bodyHtml, origin: "posted" }, media });
}
const order = (w: Warning): string => `${w.code} ${w.element} ${w.origin}`;

function explain(file: string, width: number): Warning[] {
  const out = execFileSync(SOSIE, ["explain", file, "--width", String(width)], { encoding: "utf8" });
  return JSON.parse(out).warnings;
}

function withNote(code: string, element: string): string {
  const surface = JSON.parse(read(`${CANARIES}/r3-multi-line-py.json`));
  surface.thread.body.html = fixtureHtml("f07-math-inline");
  surface.resolve.warnings = [{ code, element }];
  return JSON.stringify(surface);
}

function withRow(edit: (thread: { rows: { html: string }[]; suggestions: { html: string }[][] }) => void): string {
  const surface = JSON.parse(read(`${CANARIES}/r3-multi-line-py.json`));
  surface.resolve.warnings = [];
  edit(surface.thread);
  return JSON.stringify(surface);
}

const WARNED: readonly { name: string; input: string; loss: boolean }[] = [
  { name: "clean-rows", input: withRow(() => {}), loss: false },
  {
    name: "diff-row-class",
    input: withRow((t) => (t.rows[0]!.html = t.rows[0]!.html.replace("pl-s1", "pl-zz"))),
    loss: true,
  },
  {
    name: "suggestion-row-wrapper",
    input: withRow((t) => (t.suggestions[0]![0]!.html = `<div class="newthing">${t.suggestions[0]![0]!.html}</div>`)),
    loss: true,
  },
  { name: "plain-arabic-row", input: withRow((t) => (t.rows[0]!.html = "\u0645\u0631\u062d\u0628\u0627!")), loss: false },
  { name: "f01-table", input: markdown(fixtureHtml("f01-table")), loss: false },
  { name: "f02-alert", input: markdown(fixtureHtml("f02-alert")), loss: false },
  { name: "f03-task-list", input: markdown(fixtureHtml("f03-task-list")), loss: false },
  { name: "f07-math-inline", input: markdown(fixtureHtml("f07-math-inline")), loss: true },
  { name: "arabic", input: markdown('<p dir="auto">\u0645\u0631\u062d\u0628\u0627</p>'), loss: true },
  { name: "style", input: markdown('<p style="display:none">hidden</p>'), loss: true },
  { name: "inline-dir", input: markdown('<p dir="auto"><span dir="ltr">&#x0661;</span>-&#x0662;</p>'), loss: true },
  { name: "both-origins", input: withNote("unsupported-element", "math-renderer"), loss: true },
  { name: "f04-image", input: withMedia("f04-image"), loss: false },
  { name: "i02-image-alone", input: withMedia("i02-image-alone"), loss: false },
  { name: "i03-gif", input: withMedia("i03-gif"), loss: false },
  { name: "i04-webp", input: withMedia("i04-webp"), loss: false },
  { name: "i08-themed-picture", input: withMedia("i08-themed-picture"), loss: false },
  { name: "i10-emoji-image", input: withMedia("i10-emoji-image"), loss: false },
  { name: "f16-image-broken", input: withMedia("f16-image-broken"), loss: true },
  { name: "corrupt-image", input: withMedia("f04-image", () => Buffer.from("not an image").toString("base64")), loss: true },
  { name: "over-limit-image", input: withMedia("f04-image", () => png(4097).toString("base64")), loss: true },
];

for (const { name, input, loss } of WARNED) {
  test(`the WASM warnings of ${name} equal the native explain, with the native bytes`, async ({ page }) => {
    const errors = await open(page);
    const file = test.info().outputPath(`${name}.json`);
    writeFileSync(file, input);
    const want = native(file, 800);
    const listed = explain(file, 800);
    const seen = new Map<string, Warning>();
    for (const theme of THEMES) {
      const outcome = await run(page, job("render", input, theme, "png", 800));
      expect(outcome, theme).toMatchObject({ ok: true, sha256: want[theme] });
      if (!outcome.ok) continue;
      for (const w of outcome.warnings) {
        expect(Object.keys(w).sort(), theme).toEqual(["code", "element", "impact", "origin"]);
        seen.set(order(w), w);
      }
    }
    expect([...seen.values()].sort((a, b) => order(a).localeCompare(order(b)))).toEqual(
      [...listed].sort((a, b) => order(a).localeCompare(order(b))),
    );
    expect(listed.some((w) => w.impact === "loss")).toBe(loss);
    if (name === "both-origins") {
      const both = listed.filter((w) => w.code === "unsupported-element" && w.element === "math-renderer");
      expect(both.map((w) => w.origin).sort()).toEqual(["render", "resolve"]);
    }
    expect(errors).toEqual([]);
  });
}

function png(side: number): Buffer {
  const chunk = (type: string, data: Buffer) => {
    const head = Buffer.alloc(8);
    head.writeUInt32BE(data.length);
    head.write(type, 4, "latin1");
    const crc = Buffer.alloc(4);
    crc.writeUInt32BE(crc32(Buffer.concat([head.subarray(4), data])));
    return Buffer.concat([head, data, crc]);
  };
  const header = Buffer.alloc(13);
  header.writeUInt32BE(side, 0);
  header.writeUInt32BE(side, 4);
  header.set([8, 6, 0, 0, 0], 8);
  const row = Buffer.alloc(1 + side * 4, 0x80);
  row[0] = 0;
  const pixels = deflateSync(Buffer.concat(Array.from({ length: side }, () => row)));
  return Buffer.concat([Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]), chunk("IHDR", header), chunk("IDAT", pixels), chunk("IEND", Buffer.alloc(0))]);
}

const LARGE = 4000;
const MODULE_MEMORY = 512 << 20;

test(`twenty ${LARGE} px images keep the module memory within ${MODULE_MEMORY >> 20} MiB and match the native binary`, async ({ page }) => {
  const errors = await open(page);
  const bytes = png(LARGE).toString("base64");
  const urls = Array.from({ length: 20 }, (_, i) => `https://camo.githubusercontent.com/large-${i}`);
  const html = urls
    .map((u) => `<p dir="auto"><a target="_blank" rel="noopener noreferrer nofollow" href="${u}"><img src="${u}" alt="large ${u.slice(-2)}" style="max-width: 100%;"></a></p>`)
    .join("");
  const input = JSON.stringify({
    kind: "markdown",
    body: { html, origin: "posted" },
    media: Object.fromEntries(urls.map((u) => [u, { state: "loaded", bytes }])),
  });
  const file = test.info().outputPath("large.json");
  writeFileSync(file, input);
  const want = native(file, 700);
  const outcome = await run(page, job("render", input, "light", "png", 700));
  expect(outcome).toMatchObject({ ok: true, sha256: want.light });
  if (outcome.ok) {
    test.info().annotations.push({ type: "module-memory", description: `${outcome.memory} bytes` });
    console.log(`module memory after twenty ${LARGE} px images: ${outcome.memory} bytes`);
    expect(outcome.memory).toBeLessThanOrEqual(MODULE_MEMORY);
    expect(outcome.warnings).toContainEqual({ code: "missing-media", element: "img", impact: "loss", origin: "render" });
  }
  expect(errors).toEqual([]);
});

test("a fresh worker loads the CJK pack for the alt text of an image", async ({ page }) => {
  const errors = await open(page);
  const input = markdown(
    '<p dir="auto"><a target="_blank" rel="noopener noreferrer nofollow" href="https://example.com/a.png">' +
      '<img src="https://example.com/a.png" alt="\u65e5\u672c\u8a9e\u306e\u8aac\u660e" style="max-width: 100%;"></a></p>',
  );
  const file = test.info().outputPath("alt.json");
  writeFileSync(file, input);
  const want = native(file, 800);
  const outcome = await run(page, job("render", input, "light", "png", 800));
  expect(outcome).toMatchObject({
    ok: true,
    sha256: want.light,
    warnings: [{ code: "missing-media", element: "img", impact: "loss", origin: "render" }],
  });
  expect(errors).toEqual([]);
});

const ITALIC: readonly { key: string; packs: string[] }[] = [
  { key: "l02-i", packs: ["NotoSans-Italic.ttf"] },
  { key: "l11-italic-code", packs: ["NotoSans-Italic.ttf", "LiberationMono-Italic.ttf", "LiberationMono-BoldItalic.ttf"] },
  { key: "l12-bold-italic-code", packs: ["NotoSans-BoldItalic.ttf", "LiberationMono-Italic.ttf", "LiberationMono-BoldItalic.ttf"] },
];

for (const { key, packs } of ITALIC) {
  test(`a fresh worker draws ${key} only with its italic packs and matches the native binary`, async ({ page }) => {
    const errors = await open(page);
    const input = markdown(fixtureHtml(key));
    expect(await run(page, job("render", input, "light", "png", 800, "skip"))).toMatchObject({ ok: false, code: "pack-missing", trapped: false });
    expect(await run(page, job("render", input, "light", "png", 800))).toMatchObject({ ok: true, packs });
    const file = test.info().outputPath(`${key}.json`);
    writeFileSync(file, input);
    await matchesNative(page, file);
    expect(errors).toEqual([]);
  });
}

const THAI_LAO: { resolved: unknown; width: number; packs: string[]; png: Record<ThemeName, string> } = JSON.parse(read("crates/sosie-web/tests/thai-lao.json"));

test("a fresh worker loads the Thai and Lao word lists and fonts and draws their lines like the native binary", async ({ page }) => {
  const errors = await open(page);
  const input = JSON.stringify(THAI_LAO.resolved);
  const file = test.info().outputPath("thai-lao.json");
  writeFileSync(file, input);
  expect(native(file, THAI_LAO.width)).toEqual(THAI_LAO.png);
  const skip: Job = { kind: "render", input, theme: "light", format: "png", width: THAI_LAO.width, packs: "skip" };
  expect(await run(page, skip)).toMatchObject({ ok: false, code: "pack-missing", trapped: false });
  for (const theme of THEMES) {
    const outcome = await run(page, job("render", input, theme, "png", THAI_LAO.width));
    expect.soft(outcome, theme).toMatchObject({ ok: true, sha256: THAI_LAO.png[theme], packs: THAI_LAO.packs });
  }
  expect(errors).toEqual([]);
});

const ARABIC = "مرحبا";
const DIRECTIONS: readonly string[] = [
  JSON.parse(read("examples/comment/resolved.json")).body.html,
  `<p dir="auto">Greetings in ${ARABIC} and more.</p>`,
  '<p dir="auto">1234 5678</p>',
  `<p dir="auto">${ARABIC} first</p>`,
  '<ul dir="rtl"><li><p dir="auto">1234</p></li></ul>',
  `<blockquote dir="auto"><p dir="auto">English first</p>${ARABIC}</blockquote>`,
  `<p dir="auto"><strong>${ARABIC}</strong> first</p>`,
  `<p dir="auto"><bdi>English</bdi> ${ARABIC}</p>`,
  `<blockquote dir="auto"><p dir="LTR">English</p>${ARABIC}</blockquote>`,
  fixtureHtml("f02-alert"),
  fixtureHtml("f02-alert").replace(/<\/div>$/, `<p dir="auto">${ARABIC}</p></div>`),
];

test("each block that the browser lays out right to left is the block sosie reports", async ({ page }) => {
  const errors = await open(page);
  for (const [index, html] of DIRECTIONS.entries()) {
    const file = test.info().outputPath(`direction-${index}.json`);
    writeFileSync(file, markdown(html));
    const reported = [...new Set(explain(file, 800).filter((w) => w.code === "rtl-unsupported").map((w) => w.element))].sort();
    const laidOut = await page.evaluate((html) => {
      const host = document.createElement("div");
      host.innerHTML = html;
      document.body.append(host);
      const blocks = host.querySelectorAll("p, h1, h2, h3, h4, h5, h6, ul, ol, li, blockquote, pre, div, table, thead, tbody, tr, th, td");
      const keys = [...blocks]
        .filter((el) => getComputedStyle(el).direction === "rtl")
        .map((el) => {
          const named = ["markdown-alert", "markdown-alert-title", "highlight"].find((c) => el.classList.contains(c));
          return named ? `${el.localName}.${named}` : el.localName;
        });
      host.remove();
      return [...new Set(keys)].sort();
    }, html);
    expect(laidOut, html).toEqual(reported);
  }
  expect(errors).toEqual([]);
});
