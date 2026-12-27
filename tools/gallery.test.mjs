import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { cpSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { images, inParity, MANIFEST, references } from "./gallery.mjs";

const repo = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const manifest = JSON.parse(readFileSync(join(repo, MANIFEST), "utf8"));

function copy(edit = {}) {
  const root = mkdtempSync(join(tmpdir(), "gallery-"));
  for (const path of ["docs/GALLERY.md", MANIFEST, "tests/golden/page/comment"]) {
    cpSync(join(repo, path), join(root, path), { recursive: true });
  }
  for (const entry of manifest.entries) for (const { file } of images(entry)) writeFileSync(join(root, file), "");
  for (const [path, change] of Object.entries(edit)) {
    mkdirSync(dirname(join(root, path)), { recursive: true });
    writeFileSync(join(root, path), change(readFileSync(join(root, path), "utf8")));
  }
  return root;
}

const first = (text, from, to) => {
  const i = text.indexOf(from);
  assert.notEqual(i, -1, `${from} not found`);
  return text.slice(0, i) + to + text.slice(i + from.length);
};

test("the committed documents show every entry", () => {
  assert.deepEqual(references(copy(), manifest), []);
});

test("a light image that shows the other source fails", () => {
  const swap = (text) => first(text, 'src="gallery/m36-python-390-light-sosie.png"', 'src="gallery/m36-python-390-light-chromium.png"');
  assert.deepEqual(references(copy({ "docs/GALLERY.md": swap }), manifest), [
    "docs/GALLERY.md: picture pairs docs/gallery/m36-python-390-dark-sosie.png with docs/gallery/m36-python-390-light-chromium.png",
    "docs/GALLERY.md: m36-python-390 shows chromium, expected chromium, sosie",
    "docs/GALLERY.md: missing m36-python-390",
  ]);
});

test("a worktree without the captures gets the command that fetches them", () => {
  const empty = mkdtempSync(join(tmpdir(), "goldens-"));
  const run = spawnSync(process.execPath, [join(repo, "tools/gallery.mjs"), "--check", "sosie"], { env: { ...process.env, GOLDENS_DIR: empty }, encoding: "utf8" });
  assert.equal(run.status, 1);
  assert.equal(run.stderr, `${empty} lacks page-comment and page-review. Run tools/fetch-goldens.sh, or set GOLDENS_DIR to a folder with the captures.\n`);
});

const M36 = /<td><a href="gallery\/m36-python-390-light-chromium\.png">[\s\S]*?<\/tr>/;

test("a comparison hidden in an HTML comment does not count", () => {
  const hide = (text) => text.replace(M36, (row) => `<!--${row}-->`);
  assert.deepEqual(references(copy({ "docs/GALLERY.md": hide }), manifest), ["docs/GALLERY.md: missing m36-python-390"]);
});

test("swapped columns and a stray image fail", () => {
  const swap = (text) =>
    text.replace(/m02-prose-wrap-800-(light|dark)-(chromium|sosie)/g, (_, theme, source) => `m02-prose-wrap-800-${theme}-${source === "chromium" ? "sosie" : "chromium"}`);
  const stray = (text) => `${text}\n![x](gallery/chart-646-light-sosie.png)\n`;
  assert.deepEqual(references(copy({ "docs/GALLERY.md": (t) => stray(swap(t)) }), manifest), [
    "docs/GALLERY.md: docs/gallery/chart-646-light-sosie.png is shown outside a picture",
    "docs/GALLERY.md: m02-prose-wrap-800 shows sosie, chromium, expected chromium, sosie",
    "docs/GALLERY.md: missing m02-prose-wrap-800",
  ]);
});

test("a comparison inside inline code or with a negated dark query fails", () => {
  const code = (text) => text.replace(M36, (row) => "`" + row.replace(/\n/g, " ") + "`");
  assert.deepEqual(references(copy({ "docs/GALLERY.md": code }), manifest), ["docs/GALLERY.md: missing m36-python-390"]);
  const negated = (text) => first(text, 'media="(prefers-color-scheme: dark)"', 'media="not (prefers-color-scheme: dark)"');
  assert.deepEqual(references(copy({ "docs/GALLERY.md": negated }), manifest), [
    "docs/GALLERY.md: a picture needs one dark source and one img",
    "docs/GALLERY.md: m02-prose-wrap-800 shows sosie, expected chromium, sosie",
    "docs/GALLERY.md: missing m02-prose-wrap-800",
  ]);
});

test("a whole review is in the parity suite only when every thread is", () => {
  assert.equal(inParity(repo, "review-6147768842"), true);
  assert.equal(inParity(repo, "review-6147756268"), false);
  assert.equal(inParity(repo, "r1-one-line"), true);
  assert.equal(inParity(repo, "r1-wrap"), false);
});
