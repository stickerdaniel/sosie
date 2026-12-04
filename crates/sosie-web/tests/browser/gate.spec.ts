import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { basename, join } from "node:path";
import { expect, test, type Page } from "@playwright/test";
import { resolved as galleryComment } from "../../../../tools/gallery.mjs";
import { images as slotImages, LOCK, slots } from "../../../../tools/slots.mjs";
import { ROOT, SOSIE } from "./paths.ts";
import type { FormatName, Job, Outcome, ThemeName } from "./protocol.ts";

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
  execFileSync(SOSIE, ["render", input, prefix, "--width", String(width), "--format", "png"], {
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

test(`the site slots render without packs to ${LOCK}`, async ({ page }) => {
  const errors = await open(page);
  const lock: Record<string, string> = JSON.parse(read(LOCK));
  const images = slotImages(slots(ROOT));
  expect(images.map((image) => image.file).sort()).toEqual(Object.keys(lock).sort());
  for (const { slot, width, theme, file } of images) {
    const outcome = await run(page, job(slot.export, slot.input, theme, "png", width, "skip"));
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
